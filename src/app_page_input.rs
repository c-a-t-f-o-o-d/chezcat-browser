//! Native content input follows the document that produced the displayed hit.
use super::page_document::PageDocument;
use crate::html::user_action::By;
use super::page_worker::{Command, PageKey, Refusal, Ticket};
use super::{App, Drag, Focus, PlatformAction, View};
use crate::forms::Kind;
use crate::layout::ControlBox;
use super::page_presentation::shown_page::{ControlPlace, ShownContent};
use crate::scripting::{AnchorMouseInput, KeyboardInput, NativeMouseEvent, Outcome};
use std::collections::VecDeque;
#[path="app_page_clipboard.rs"]
mod clipboard;
#[path="app_page_pointer.rs"]
mod pointer;
use pointer::{Pointer, Pressed, Series};

#[derive(Clone)]
pub(super) struct Picker {
    pub(super) node: usize,
    pub(super) bounds: super::SelectPopupBox,
    pub(super) rows: std::sync::Arc<[Option<(usize, usize)>]>,
    highlighted: Option<usize>,
    generation: Option<u64>,
}
mod picker_bytes {
    use super::*;
    use crate::app::SelectPopupBox;
    use crate::wire::wire;
    wire!(struct SelectPopupBox { x, y, width, height, row_height, visible, scale });
    wire!(struct Picker { node, bounds, rows, highlighted, generation });
}
impl Picker {
    pub(super) fn capture(
        node: usize,
        state: &crate::forms::SelectState,
        bounds: super::SelectPopupBox,
        generation: Option<u64>,
    ) -> Self {
        let rows: Vec<_> = state
            .rows
            .iter()
            .map(|row| match row {
                crate::forms::SelectRow::Option(i) => state
                    .options
                    .get(*i)
                    .filter(|o| !o.disabled)
                    .map(|o| (*i, o.node)),
                crate::forms::SelectRow::Group { .. } => None,
            })
            .collect();
        let highlighted = state
            .selected
            .and_then(|i| {
                rows.iter()
                    .position(|o| o.is_some_and(|(index, _)| index == i))
            })
            .or_else(|| rows.iter().position(Option::is_some));
        Self {
            node,
            bounds,
            rows: rows.into(),
            highlighted,
            generation,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Translation {
    pub(crate) key: InputId,
    pub(crate) units: VecDeque<u16>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct InputId {
    pub(crate) page_key: PageKey,
    pub(crate) sequence: u64,
}
/// The number of a view that the window has shown. An input names the view it
/// was for. The page learns which views the window has left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ShownView(pub(super) u64);

pub(crate) struct Request {
    id: InputId,
    action: PageInput,
    view: Option<ShownView>,
    pending_control: Option<PendingControlHit>,
    background: Option<BackgroundHit>,
}

/// What a presented frame says about hits. It outlives the frame, which the
/// window takes as soon as it can.
pub(super) struct HitView {
    revision: u64,
    generation: Option<u64>,
    paint_refused: bool,
    scroll: i32,
    scroll_x: i32,
    layout: Option<std::sync::Arc<crate::layout::ViewportLayout>>,
}
impl HitView {
    pub(super) fn of(frame: &super::page_presentation::NativePageFrame, layout: Option<std::sync::Arc<crate::layout::ViewportLayout>>) -> Self {
        Self {
            revision: frame.revision,
            generation: frame.dom_generation,
            paint_refused: frame.paint_refused,
            scroll: frame.scroll,
            scroll_x: frame.scroll_x,
            layout,
        }
    }
}

/// Where the window shows a control. The page itself knows its style.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FieldPlace {
    node: usize,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    scale: i32,
}

impl FieldPlace {
    fn of(control: &ControlPlace) -> Self {
        Self { node: control.node, x: control.x, y: control.y, width: control.width, height: control.height, scale: control.scale }
    }

    /// The control of the last frame of the page, at the place in the window.
    fn on(self, last: Option<&ControlBox>) -> Option<ControlBox> {
        let last = last.filter(|control| control.node == self.node)?.clone();
        Some(ControlBox { x: self.x, y: self.y, width: self.width, height: self.height, scale: self.scale, ..last })
    }
}

/// The displayed frame and place that a press or release was matched with.
#[derive(Clone, Copy)]
struct BackgroundHit {
    revision: u64,
    scroll: i32,
    scroll_x: i32,
    element: Option<usize>,
    x: i32,
    y: i32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct PointerViewport {
    width: i32,
    height: i32,
    top: i32,
    bottom: i32,
    scroll: i32,
    scroll_x: i32,
    zoom: u32,
}

#[derive(Clone, Copy)]
struct PendingControlHit {
    revision: u64,
    generation: Option<u64>,
    node: usize,
    x: i32,
    y: i32,
    viewport: PointerViewport,
}

impl Request {
    /// The page can change or scroll before it hears of a click. The click
    /// still counts when the last view has the same thing at its place.
    pub(super) fn refresh_background_hit(&mut self, frame: &HitView, current: Option<u64>) {
        let Some(basis) = self.background else { return; };
        if frame.generation != current || frame.revision < basis.revision || frame.paint_refused { return; }
        let Some(viewport) = frame.layout.as_deref() else { return; };
        // Content has moved with the page since then, and fixed content has not.
        let places = [(basis.x.saturating_add(basis.scroll_x - frame.scroll_x), basis.y),
            (basis.x, basis.y.saturating_add(frame.scroll - basis.scroll))];
        let place = places.into_iter().find(|&(x, y)| viewport.element_node_at(x, y) == basis.element).unwrap_or(places[0]);
        let element = viewport.element_node_at(place.0, place.1);
        let found = pointer::target_at(viewport, place.0, place.1);
        match &mut self.action {
            PageInput::Press { generation, target, rect, x, y, .. } if *target == found && element == basis.element => {
                if let Some(rect) = rect {
                    let Some(fresh) = viewport.control(rect.node) else { return; };
                    *rect = FieldPlace::of(&fresh);
                }
                (*x, *y) = place;
                *generation = current;
            }
            // The handlers of the press can replace the content under the
            // mouse. A release on plain content goes to what is there now.
            // One on a control or link needs that same control or link.
            PageInput::Release { generation, target, pointer, .. }
                if *target == found || matches!((*target, found),
                    (Target::Content(_) | Target::Background, Target::Content(_) | Target::Background)) =>
            {
                *generation = current;
                *target = found;
                if let Some(pointer) = pointer { pointer.node = element; }
            }
            PageInput::Anchor { generation, node, pointer, .. } if found == Target::Link(*node) => {
                *generation = current;
                if let Some(pointer) = pointer { pointer.node = element; }
            }
            _ => return,
        }
        // The view of the click may be left now.
        self.view = None;
    }

    pub(super) fn key_down_for_text(&self) -> Option<InputId> {
        match &self.action {
            PageInput::Key(input, None, None) if input.down => Some(self.id),
            _ => None,
        }
    }

    pub(super) fn is_text_for_key(&self, source: InputId) -> bool {
        matches!(self.action, PageInput::Text { key: Some(key), .. } if key == source)
    }

    pub(super) fn is_hover(&self) -> bool {
        matches!(self.action, PageInput::Hover { .. })
    }

    pub(super) fn hover_basis(&self) -> Option<(Option<u64>, ShownView)> {
        let PageInput::Hover { generation, .. } = &self.action else { return None };
        Some((*generation, self.view?))
    }

    #[cfg(test)]
    pub(super) fn hover_for_test(page_key: PageKey, sequence: u64, node: Option<usize>,
        view: ShownView) -> Self {
        Self {
            id: InputId { page_key, sequence },
            action: PageInput::Hover { generation: None, node },
            view: Some(view),
            pending_control: None,
            background: None,
        }
    }
}
const MAX_PENDING_INPUT: usize = 128;

#[derive(Clone, Default)]
pub(crate) struct FocusOrder(std::sync::Arc<[TabStop]>);
#[derive(Clone, Copy)]
struct TabStop {
    rank: (u8, i32),
    node: usize,
    y: i32,
    height: i32,
    fixed: bool,
}

impl FocusOrder {
    pub(super) fn capture(
        forms: &crate::forms::Forms,
        viewport: &crate::layout::ViewportLayout,
        document: Option<&crate::html::Document>,
    ) -> Self {
        let mut order: Vec<_> = viewport
            .controls
            .iter()
            .filter_map(|rect| {
                let control = forms.controls.get(&rect.node)?;
                if !control.focusable() || control.tab_index < 0 {
                    return None;
                }
                Some(TabStop {
                    rank: if control.tab_index > 0 {
                        (0, control.tab_index)
                    } else {
                        (1, 0)
                    },
                    node: rect.node,
                    y: rect.y,
                    height: rect.height,
                    fixed: viewport.control_is_fixed(rect.node),
                })
            })
            .collect();
        if let Some(document) = document {
            order.retain(|stop| !crate::focusable::is_inert(document, stop.node));
            order.extend(viewport.focus_areas.iter().filter(|&node| !forms.controls.contains_key(node)).filter_map(|&node| {
                let index = crate::focusable::tab_index(document, node).filter(|&index| index >= 0)?;
                if crate::focusable::is_inert(document, node) { return None; }
                let (y, height, fixed) = viewport.focus_place(document, node)?;
                Some(TabStop { rank: if index > 0 { (0, index) } else { (1, 0) }, node, y, height, fixed })
            }));
        }
        order.sort_unstable_by_key(|stop| (stop.rank, stop.node));
        Self(order.into())
    }
    fn next(&self, current: Option<usize>, back: bool) -> Option<TabStop> {
        let current = current.and_then(|n| self.0.iter().position(|r| r.node == n));
        let next = match (current, back) {
            (Some(i), true) => i.checked_sub(1),
            (Some(i), false) => i.checked_add(1),
            (None, true) => self.0.len().checked_sub(1),
            (None, false) => Some(0),
        }?;
        self.0.get(next).copied()
    }
    fn next_for_document(
        &self, document: &crate::html::Document, current: Option<usize>, back: bool,
    ) -> Option<TabStop> {
        let start = document.fragment_focus_start.get();
        document.fragment_focus_start.set(None);
        // An element that Tab does not reach can hold the focus too.
        let outside = current.filter(|node| !self.0.iter().any(|stop| stop.node == *node));
        if let Some(start) = start.filter(|_| current.is_none()).or(outside) {
            if let Some((previous, next)) = self.neighbors_in_tree(document, start) {
                return if back { previous } else { next };
            }
        }
        self.in_tree_order(document).next(current, back)
    }

    /// The stops that still take the focus after the page changed.
    fn kept(&self, document: &crate::html::Document, forms: &crate::forms::Forms) -> Self {
        Self(self.0.iter().filter(|stop| document.nodes.connected(stop.node) && crate::focusable::holds(document, forms, stop.node)).copied().collect())
    }

    /// Scripts can move elements, so storage order is not tree order.
    fn in_tree_order(&self, document: &crate::html::Document) -> Self {
        let mut places: std::collections::HashMap<usize, usize> = self.0.iter().map(|stop| (stop.node, usize::MAX)).collect();
        let (mut stack, mut place) = (vec![0], 0);
        while let Some(node) = stack.pop() {
            place += 1;
            if place > document.nodes.len() { break; }
            if let Some(slot) = places.get_mut(&node) { *slot = place; }
            if !document.parked_template(node) { stack.extend(document.nodes[node].children.iter().rev()); }
        }
        let mut order = self.0.to_vec();
        order.sort_by_key(|stop| (stop.rank, places[&stop.node]));
        Self(order.into())
    }

    fn neighbors_in_tree(
        &self, document: &crate::html::Document, start: usize,
    ) -> Option<(Option<TabStop>, Option<TabStop>)> {
        // Controls are bounded by the rendered order. Match their identities in
        // live tree order because DOM insertion can move a node past older IDs.
        let mut stops = std::collections::HashMap::new();
        stops.try_reserve(self.0.len()).ok()?;
        stops.extend(self.0.iter().map(|stop| (stop.node, *stop)));
        let mut path = vec![document.nodes.first()?.children.iter()];
        let mut remaining = document.nodes.len().checked_sub(1)?;
        let mut reached = false;
        let mut previous = None;
        while let Some(children) = path.last_mut() {
            let Some(&node) = children.next() else { path.pop(); continue; };
            remaining = remaining.checked_sub(1)?;
            let entry = document.nodes.get(node)?;
            if node == start {
                reached = true;
            } else if let Some(&stop) = stops.get(&node) {
                if reached { return Some((previous, Some(stop))); }
                previous = Some(stop);
            }
            if !entry.children.is_empty() && !document.parked_template(node) {
                path.try_reserve(1).ok()?;
                path.push(entry.children.iter());
            }
        }
        reached.then_some((previous, None))
    }

    pub(super) fn next_node_for_document(
        &self, document: &crate::html::Document, current: Option<usize>, back: bool,
    ) -> Option<usize> {
        self.next_for_document(document, current, back).map(|stop| stop.node)
    }
}

pub(crate) struct TabOrder {
    generation: Option<u64>,
    order: FocusOrder,
    active_summary: Option<usize>,
    /// The direction of the text in the field with the focus.
    line: Option<bool>,
}

pub(crate) struct FormContext {
    current: crate::navigation::Location,
    base: crate::navigation::Location,
    policy: crate::csp::PolicySet,
    home_search: bool,
    generation: Option<u64>,
    visible: Option<std::sync::Arc<[usize]>>,
}
pub(crate) struct AcceptedForm {
    current: crate::navigation::Location,
    submission: crate::forms::Submission,
    candidate: Option<crate::password_forms::Candidate>,
}
impl std::fmt::Debug for AcceptedForm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AcceptedForm")
    }
}

pub(crate) enum PageInput {
    Hover { generation: Option<u64>, node: Option<usize> },
    /// A press ends without a release that the page hears of.
    Lift,
    ContextLink{generation:Option<u64>,node:usize,href:String},
    Clipboard(clipboard::Acknowledgement),
    Key(KeyboardInput, Option<TabOrder>, Option<Box<FormContext>>),
    Text {
        key: Option<InputId>,
        ch: char,
    },
    Press {
        generation: Option<u64>,
        target: Target,
        rect: Option<FieldPlace>,
        x: i32,
        y: i32,
        shift: bool,
        button: u8,
        pointer: Option<Pointer>,
    },
    Release {
        generation: Option<u64>,
        press: InputId,
        target: Target,
        form: Option<Box<FormContext>>,
        image_point: Option<(i32, i32)>,
        pointer: Option<Pointer>,
    },
    Anchor {
        generation: Option<u64>,
        press: InputId,
        node: usize,
        input: AnchorMouseInput,
        pointer: Option<Pointer>,
    },
    DragField {
        generation: Option<u64>,
        press: InputId,
        node: usize,
        rect: FieldPlace,
        x: i32,
        y: i32,
    },
    PickerKey {
        input: KeyboardInput,
        node: usize,
    },
    Choose {
        node: usize,
        index: usize,
        option: usize,
        generation: Option<u64>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    Background,
    Control(usize),
    Label { node: usize, control: usize },
    Content(usize),
    Link(usize),
}

#[derive(Debug)]
pub(crate) enum Effect {
    ContextLink{href:String,download:Option<String>},
    Clipboard(clipboard::Offer),
    /// Moves the page or its selection.
    Scroll {
        key: u32,
        ctrl: bool,
        shift: bool,
    },
    Address,
    KeepSelection,
    Reveal(i32, i32),
    Submit(AcceptedForm),
    HomeSearch { current: crate::navigation::Location, input: String },
    Message(String),
    Validation(Option<String>),
    OpenPicker(usize),
    PickerKey {
        node: usize,
        key: u32,
        shift: bool,
    },
    Anchor {
        href: String,
        download: Option<String>,
        input: AnchorMouseInput,
    },
}

#[derive(Default, Debug)]
pub(crate) struct InputResult {
    id: Option<InputId>,
    pub(crate) outcome: Outcome,
    pub(crate) effect: Option<Effect>,
}

#[cfg(test)]
impl InputResult {
    /// What a page says of a form that the user sent.
    pub(super) fn sent(current: crate::navigation::Location, submission: crate::forms::Submission,
        candidate: Option<crate::password_forms::Candidate>) -> Self {
        Self { effect: Some(Effect::Submit(AcceptedForm { current, submission, candidate })), ..Self::default() }
    }
}

#[derive(Default)]
pub(crate) struct InputState {
    clipboard: Option<clipboard::Editor>,
    page_key: Option<PageKey>,
    press: Option<(InputId, Target)>,
    pressed: Option<Pressed>,
    anchor: Option<(u8, String, Option<String>)>,
    /// The control or summary that the space key holds down.
    space: Option<usize>,
    summary_press: Option<usize>,
    /// The part of a formula whose text goes on with the next letter.
    typed: Option<usize>,
    label_focus: bool,
    text: VecDeque<(InputId, VecDeque<char>, bool)>,
    /// The control that the last press or drag names, from the last frame.
    field: Option<ControlBox>,
    /// The last frame of the page, for a key or a paste into a field.
    shown: Option<std::sync::Arc<crate::layout::ViewportLayout>>,
    /// The last view that the window has left.
    left: u64,
}

impl InputState {
    pub(super) fn leave_views(&mut self, through: u64) { self.left = self.left.max(through); }

    /// Whether the window still shows a view.
    pub(super) fn shows(&self, view: ShownView) -> bool { view.0 > self.left }

    /// Find what a press or a drag needs from the last frame of this page.
    pub(super) fn look(&mut self, input: &Request, frame: &HitView) {
        self.shown = frame.layout.clone().filter(|_| match &input.action {
            PageInput::Key(input, ..) => input.down,
            PageInput::Text { .. } | PageInput::Clipboard(_) => true,
            _ => false,
        });
        let node = match &input.action {
            PageInput::Press { rect: Some(rect), .. } | PageInput::DragField { rect, .. } => rect.node,
            _ => return,
        };
        self.field = frame.layout.as_ref().and_then(|layout| layout.controls.iter().find(|control| control.node == node)).cloned();
    }
}

mod bytes {
    use super::*;
    use crate::forms::Submission;
    use crate::wire::wire;
    wire!(struct InputId { page_key, sequence });
    wire!(struct ShownView(number));
    wire!(struct Request { id, action, view, pending_control, background });
    wire!(struct BackgroundHit { revision, scroll, scroll_x, element, x, y });
    wire!(struct PointerViewport { width, height, top, bottom, scroll, scroll_x, zoom });
    wire!(struct PendingControlHit { revision, generation, node, x, y, viewport });
    wire!(struct FieldPlace { node, x, y, width, height, scale });
    wire!(struct FocusOrder(stops));
    wire!(struct TabStop { rank, node, y, height, fixed });
    wire!(struct TabOrder { generation, order, active_summary, line });
    wire!(struct FormContext { current, base, policy, home_search, generation, visible });
    wire!(struct AcceptedForm { current, submission, candidate });
    wire!(struct Submission { location, request });
    wire!(struct AnchorMouseInput { button, ctrl, shift, alt, meta, client_x, client_y, screen_x, screen_y });
    wire!(struct NativeMouseEvent { input, detail });
    wire!(enum PageInput {
        Hover { generation, node }, Lift, ContextLink { generation, node, href }, Clipboard(answer), Key(input, order, form), Text { key, ch },
        Press { generation, target, rect, x, y, shift, button, pointer }, Release { generation, press, target, form, image_point, pointer },
        Anchor { generation, press, node, input, pointer }, DragField { generation, press, node, rect, x, y },
        PickerKey { input, node }, Choose { node, index, option, generation },
    });
    wire!(enum Target { Background, Control(node), Label { node, control }, Content(node), Link(node) });
    wire!(struct InputResult { id, outcome, effect });
    wire!(enum Effect {
        ContextLink { href, download }, Clipboard(offer), Scroll { key, ctrl, shift }, Address, KeepSelection, Reveal(top, bottom), Submit(form),
        HomeSearch { current, input }, Message(text), Validation(text), OpenPicker(node), PickerKey { node, key, shift },
        Anchor { href, download, input },
    });
}

fn expected_text(input: &KeyboardInput) -> Option<&str> {
    if !input.down || input.meta || input.ctrl && !input.alt || input.alt && !input.ctrl {
        return None;
    }
    if super::keyboard::named_key(input.key_code).is_some() {
        return (input.key_code == 0x20).then_some(" ");
    }
    let key = input.key.as_str();
    (!key.is_empty()
        && key.len() <= 64
        && !matches!(key, "Dead" | "Unidentified")
        && !key.chars().any(char::is_control))
    .then_some(key)
}

/// Enter on a focused link clicks it and then opens it.
fn follow_link(doc: &mut PageDocument, link: usize, input: AnchorMouseInput, result: &mut InputResult) {
    if let Some(page) = &mut doc.scripting {
        page.begin_job();
        page.notify_user_activation();
        merge(&mut result.outcome, page.anchor_mouse_at(&mut doc.document, &mut doc.forms, link, link, NativeMouseEvent { input, detail: 0 }));
        if result.outcome.prevented || page.has_navigation_request() { return; }
    }
    if !super::anchor::connected_anchor(&doc.document, link) { return; }
    result.effect = super::anchor::address(&doc.document, link).map(|href| Effect::Anchor {
        href: href.to_owned(), download: doc.document.attr(link, "download").map(str::to_owned), input,
    });
}

fn merge(out: &mut Outcome, next: Outcome) {
    out.prevented |= next.prevented;
    out.layout_changed |= next.layout_changed;
    out.errors = out.errors.saturating_add(next.errors);
}

pub(super) fn label_source(document: &crate::html::Document, hit: usize, control: usize) -> Option<usize> {
    crate::forms::label_activation_source(document, hit, control)
}

fn event(doc: &mut PageDocument, node: usize, name: &str, cancelable: bool) -> Outcome {
    doc.scripting
        .as_mut()
        .map_or_else(Outcome::default, |page| {
            page.dispatch(&mut doc.document, &mut doc.forms, node, name, cancelable)
        })
}

fn activate_summary(doc: &mut PageDocument, target: usize, mouse: NativeMouseEvent) -> Outcome {
    if let Some(page) = &mut doc.scripting {
        return page.activate_disclosure_summary(&mut doc.document, &mut doc.forms, target, mouse);
    }
    let result = doc.document.disclosure_activation_target(target, || Ok(())).and_then(|action| {
        if let Some((_, details)) = action {
            doc.document.toggle_details_from_summary(details)?;
        }
        Ok(action.is_some())
    });
    match result {
        Ok(layout_changed) => Outcome { layout_changed, ..Outcome::default() },
        Err(_) => Outcome { errors: 1, ..Outcome::default() },
    }
}

/// A click, which a toggle of a formula answers unless the page prevents it.
fn click_toggle(doc: &mut PageDocument, toggle: Option<usize>, click: Option<(usize, NativeMouseEvent)>, out: &mut Outcome) {
    let mut sent = Outcome::default();
    pointer::plain_click(doc, click, &mut sent);
    let prevented = sent.prevented || doc.scripting.as_ref().is_some_and(|page| page.has_navigation_request());
    merge(out, sent);
    let Some(toggle) = toggle.filter(|&node| !prevented && doc.document.nodes.connected(node) && crate::mathml::action::toggles(&doc.document, node)) else { return };
    merge(out, super::formula_action::step(doc, toggle));
}

/// The same for a key, which has no place.
fn press_toggle(doc: &mut PageDocument, toggle: usize, shift: bool, out: &mut Outcome) {
    let mouse = NativeMouseEvent { input: AnchorMouseInput { shift, ..Default::default() }, detail: 0 };
    click_toggle(doc, Some(toggle), Some((toggle, mouse)), out);
}

/// A key or a letter for a part of a formula that takes text.
fn type_formula(doc: &mut PageDocument, node: usize, edit: crate::mathml::action::Edit, first: bool, out: &mut Outcome) {
    let Some(changed) = super::formula_action::type_text(doc, node, edit, first) else { return };
    let told = changed.layout_changed;
    merge(out, changed);
    if let Some(page) = doc.scripting.as_mut().filter(|_| told) { merge(out, page.formula_input(&mut doc.document, &mut doc.forms, node)); }
}

fn edited(
    doc: &mut PageDocument,
    node: usize,
    edit: impl FnOnce(&mut crate::forms::Control),
) -> Outcome {
    let Some(control) = doc.forms.controls.get_mut(&node).filter(|c| c.editable()) else {
        return Outcome::default();
    };
    let (before, by_user) = (control.value.text(), control.last_value_change_user);
    edit(control);
    if control.value.text() == before {
        return Outcome::default();
    }
    control.mark_user_value_change();
    doc.forms.note_edit(node, before, by_user);
    if let Some(page) = &mut doc.scripting {
        page.invalidate_geometry();
        page.begin_job();
    }
    event(doc, node, "input", false)
}

fn activate(
    doc: &mut PageDocument,
    node: usize,
    form: Option<&FormContext>,
    image_point: Option<(i32, i32)>,
    click: Option<(usize, NativeMouseEvent)>,
    effect: &mut Option<Effect>,
) -> Outcome {
    let Some(control) = doc.forms.controls.get(&node).filter(|c| !c.disabled) else {
        return Outcome::default();
    };
    let kind = control.kind;
    let owner = control.owner;
    let old = control.checked;
    let old_indeterminate = control.indeterminate;
    let previous = (kind == Kind::Radio)
        .then(|| {
            doc.forms
                .controls
                .iter()
                .find(|(candidate, c)| c.checked && doc.forms.same_radio_group(**candidate, node))
                .map(|(&id, _)| id)
        })
        .flatten();
    if let Some(page) = &mut doc.scripting {
        page.begin_job();
    }
    let checkable = matches!(kind, Kind::Radio | Kind::Checkbox);
    if checkable {
        doc.forms.toggle(node);
        if let Some(page) = &mut doc.scripting {
            page.invalidate_geometry();
        }
    }
    let changed = checkable && doc.forms.controls[&node].checked != old;
    let mut out = pointer::control_click(doc, node, click);
    if checkable && out.prevented {
        if kind == Kind::Radio && previous.is_some_and(|n| doc.forms.same_radio_group(n, node)) {
            doc.forms.check_radio(previous.unwrap());
        } else if let Some(c) = doc.forms.controls.get_mut(&node) {
            c.checked = kind != Kind::Radio && old;
            if kind == Kind::Checkbox { c.indeterminate = old_indeterminate; }
        }
    } else if changed && doc.forms.controls.get(&node).is_some_and(|c| !c.disabled) {
        merge(&mut out, event(doc, node, "input", false));
        merge(&mut out, event(doc, node, "change", false));
    }
    out.layout_changed |= checkable;
    if !out.prevented && doc.forms.controls.get(&node).is_some_and(|c| !c.disabled) {
        match kind {
            Kind::Submit | Kind::Image => {
                if let Some(owner) = owner {
                    if let Some((x, y)) = image_point.filter(|_| kind == Kind::Image) {
                        if let Err(err) = doc.forms.select_image_point(node, x, y) {
                            *effect = Some(Effect::Message(err));
                            return out;
                        }
                    }
                    if let Some(context) = form {
                        submit(doc, owner, Some(node), context, &mut out, effect);
                    }
                }
                // Missing form ownership is an inert submission default,
                // not a native navigation or error after click dispatch.
            }
            Kind::Reset => {
                if let Some(owner) = owner {
                    let reset = event(doc, owner, "reset", true);
                    let cancelled = reset.prevented;
                    merge(&mut out, reset);
                    if !cancelled {
                        match crate::scripting::reset_form(
                            &mut doc.document,
                            &mut doc.forms,
                            doc.scripting.as_mut(),
                            owner,
                        ) {
                            Ok(next) => merge(&mut out, next),
                            Err(e) => *effect = Some(Effect::Message(e)),
                        }
                    }
                }
            }
            Kind::Select => *effect = Some(Effect::OpenPicker(node)),
            Kind::Unsupported => {
                *effect = Some(Effect::Message(format!(
                    "{} in this build.",
                    doc.forms.controls[&node].caption
                )))
            }
            _ => {}
        }
    }
    out
}

fn submit(
    doc: &mut PageDocument,
    owner: usize,
    submitter: Option<usize>,
    context: &FormContext,
    out: &mut Outcome,
    effect: &mut Option<Effect>,
) {
    let previous = doc
        .scripting
        .as_mut()
        .map(|page| page.set_native_submission(Some(owner)));
    let result = (|| -> Result<Option<Effect>, String> {
        let marked = doc.forms.show_validity_of_form(owner);
        let (validation, invalid, unhandled) = if let Some(page) = &mut doc.scripting {
            if marked { page.invalidate_geometry(); }
            page.validate_native_submission(&mut doc.document, &mut doc.forms, owner, submitter)?
        } else {
            let snapshot =
                doc.forms
                    .validation_snapshot(&doc.document, owner, submitter, usize::MAX)?;
            (
                Outcome::default(),
                !snapshot.nodes.is_empty(),
                snapshot.nodes.first().copied(),
            )
        };
        merge(out, validation);
        if invalid {
            let Some(node) = unhandled else {
                return Ok(None);
            };
            let previous = doc.document.native_focus.get();
            if let Some(page) = &mut doc.scripting {
                merge(
                    out,
                    page.focus_transition(&mut doc.document, &mut doc.forms, previous, Some(node)),
                );
            } else {
                crate::focusable::move_to(&doc.document, &mut doc.forms, Some(node));
            }
            let message = match &doc.scripting {
                Some(page) => {
                    page.control_validation_report_message(&doc.document, &doc.forms, node)?
                }
                None => doc.forms.validation_message(&doc.document, node)?,
            };
            return Ok(Some(Effect::Validation(Some(message))));
        }
        if let Some(page) = &mut doc.scripting {
            let submitted =
                page.dispatch_submit(&mut doc.document, &mut doc.forms, owner, submitter);
            let cancelled = submitted.prevented;
            merge(out, submitted);
            if cancelled || page.has_navigation_request() {
                return Ok(Some(Effect::Validation(None)));
            }
        }
        if context.home_search {
            if let Some(input) = super::home_search::submitted_value(
                &doc.document, &doc.forms, owner, submitter,
            )? {
                return Ok(Some(Effect::HomeSearch { current: context.current.clone(), input }));
            }
        }
        let mut submission = if let Some(page) = &mut doc.scripting {
            let (outcome, submission) = page.prepare_user_form_submission(
                &mut doc.document, &mut doc.forms, owner, submitter, &context.current, &context.base,
            );
            merge(out, outcome);
            let Some(submission) = submission? else {
                return Ok(Some(Effect::Validation(None)));
            };
            submission
        } else {
            doc.forms.validated_submit_request_with_policy(
                &doc.document, owner, submitter, &context.current, &context.base,
                &context.policy,
            )?
        };
        context.policy.allows_form_action(&submission.location)?;
        if context.policy.form_post_opaque_origin()? {
            if let crate::http::Request::FormPost { origin, .. } = &mut submission.request {
                *origin = None;
            }
        }
        let generation_matches = doc
            .scripting
            .as_ref()
            .map_or(context.generation.is_none(), |p| {
                context.generation.is_some() && p.dom_commit_generation() == context.generation
            });
        let candidate = context
            .visible
            .as_ref()
            .filter(|_| generation_matches && !out.layout_changed)
            .and_then(|visible| {
                crate::password_forms::capture(
                    &doc.document,
                    &doc.forms,
                    visible,
                    &context.current,
                    &context.base,
                    owner,
                    submitter,
                    &submission,
                    true,
                )
            });
        Ok(Some(Effect::Submit(AcceptedForm {
            current: context.current.clone(),
            submission,
            candidate,
        })))
    })();
    if let (Some(page), Some(previous)) = (&mut doc.scripting, previous) {
        page.set_native_submission(previous);
    }
    *effect = result.unwrap_or_else(|err| Some(Effect::Message(err)));
}

/// Whether the space key clicks a control. It opens a list at once instead.
fn takes_space(doc: &PageDocument, node: usize) -> bool {
    doc.forms.controls.get(&node).is_some_and(|control| !control.disabled
        && matches!(control.kind, Kind::Submit | Kind::Image | Kind::Reset | Kind::Button | Kind::Checkbox | Kind::Radio))
}

/// A key shows where the focus is, unless it belongs to a shortcut or only
/// changes what other keys mean.
fn note_key(doc: &mut PageDocument, input: &KeyboardInput) {
    let modifier = matches!(input.key_code, 0x10..=0x12 | 0x14 | 0x5b | 0x5c | 0x90 | 0x91 | 0xa0..=0xa5);
    if !input.down || input.ctrl || input.alt || input.meta || modifier { return; }
    doc.document.user_action.note_pointing(false);
    if doc.document.native_focus.get().is_some() && doc.document.user_action.show_focus(true) { doc.restyle(); }
}

impl InputState {
    fn hold_space(&mut self, doc: &mut PageDocument, node: usize) {
        self.space = Some(node);
        doc.press(Some(node), By::Key);
    }

    pub(super) fn run(
        &mut self,
        doc: &mut PageDocument,
        ticket: Ticket,
        mut request: Request,
    ) -> InputResult {
        if request.id.page_key != ticket.page_key || request.pending_control.is_some() {
            return InputResult::default();
        }
        if self.typed != doc.document.native_focus.get() { self.typed = None; }
        // The end of a press counts even if the page cannot use the release.
        if matches!(request.action, PageInput::Press { .. } | PageInput::Release { .. } | PageInput::Anchor { .. } | PageInput::Lift) {
            self.space = None;
            doc.press(None, By::Pointer);
        }
        if request
            .view
            .is_some_and(|view| !self.shows(view))
        {
            if let PageInput::Key(_, order, form) = &mut request.action {
                *order = None;
                *form = None;
            } else {
                return InputResult {
                    id: Some(request.id),
                    ..Default::default()
                };
            }
        }
        let caret = |doc: &PageDocument| doc.document.native_focus.get()
            .and_then(|node| Some((node, doc.forms.controls.get(&node).filter(|control| matches!(control.kind, Kind::Text | Kind::TextArea))?)))
            .map(|(node, control)| (node, control.value.cursor, control.value.chars.len()));
        let before = caret(doc);
        let result = self.execute(doc, request.id, request.action);
        // What a key or a paste does keeps the caret in view.
        if let (Some(shown), Some(now)) = (self.shown.take(), caret(doc).filter(|now| before != Some(*now))) {
            if let (Some(rect), Some(control)) = (shown.controls.iter().find(|rect| rect.node == now.0), doc.forms.controls.get_mut(&now.0)) {
                super::show_caret(rect, control);
            }
        }
        result
    }
    fn execute(
        &mut self,
        doc: &mut PageDocument,
        ticket: InputId,
        input: PageInput,
    ) -> InputResult {
        if self.page_key != Some(ticket.page_key) {
            self.clipboard=None;
            self.page_key = Some(ticket.page_key);
            self.press = None;
            self.pressed = None;
            self.anchor = None;
            self.text.clear();
            self.space = None;
            self.summary_press = None;
        }
        let mut result = InputResult {
            id: Some(ticket),
            ..Default::default()
        };
        let current = |doc: &PageDocument, generation: Option<u64>| match &doc.scripting {
            Some(page) => generation.is_some() && page.dom_commit_generation() == generation,
            None => generation.is_none(),
        };
        match input {
            PageInput::Hover { generation, node } => {
                if current(doc, generation) && node.is_none_or(|n| doc.document.nodes.get(n).is_some()) {
                    doc.document.native_hover.set(node);
                }
            }
            PageInput::Lift => {
                self.press = None;
                self.pressed = None;
                self.anchor = None;
                self.summary_press = None;
                self.label_focus = false;
            }
            PageInput::ContextLink{generation,node,href}=>{
                if current(doc,generation) && !doc.scripting.as_ref().is_some_and(|p|p.has_navigation_request())
                    && super::anchor::connected_anchor(&doc.document,node) && super::anchor::address(&doc.document,node)==Some(href.as_str()){
                    result.effect=Some(Effect::ContextLink{href,download:doc.document.attr(node,"download").map(str::to_owned)});
                }
            }
            PageInput::Clipboard(ack)=>{
                result.outcome=self.finish_clipboard(doc,ack);
            }
            PageInput::Key(mut input, tab_order, form) => {
                let shown = self.shown.clone().filter(|_| matches!(input.key_code, 0x23..=0x28));
                let focused = doc
                    .document
                    .native_focus
                    .get()
                    .filter(|&node| crate::focusable::holds(&doc.document, &doc.forms, node));
                let summary = tab_order.as_ref()
                    .filter(|order| current(doc, order.generation))
                    .and_then(|order| order.active_summary)
                    .filter(|node| focused == Some(*node) && doc.document.is_summary(*node));
                let summary_key = !input.ctrl && !input.alt && !input.meta
                    && matches!(input.key_code, 0x0d | 0x20);
                // The toggle of a formula takes the same keys.
                let toggle = focused.filter(|&node| summary_key && crate::mathml::action::toggles(&doc.document, node)
                    && tab_order.as_ref().is_some_and(|order| current(doc, order.generation)));
                let repeat = input.repeat;
                input.target = focused;
                let text = expected_text(&input).map(|s| s.chars().collect());
                let (down, key, ctrl, shift, alt) = (
                    input.down,
                    input.key_code,
                    input.ctrl,
                    input.shift,
                    input.alt,
                );
                note_key(doc, &input);
                let animated = doc.document.press_animation_key(&input);
                if let Some(page) = &mut doc.scripting {
                    page.begin_job();
                    result.outcome = page.keyboard(&mut doc.document, &mut doc.forms, input);
                }
                result.outcome.layout_changed |= animated;
                if let Some(text) = text {
                    if self.text.len() == 128 {
                        self.text.pop_front();
                    }
                    self.text
                        .push_back((ticket, text, result.outcome.prevented || (summary.is_some() || toggle.is_some()) && summary_key));
                }
                let held = if key == 0x20 && (!down || !repeat) { self.space.take() } else { None };
                if held.is_some() { doc.press(None, By::Key); }
                if let Some(summary) = summary.filter(|_| summary_key) {
                    if !result.outcome.prevented && doc.document.native_focus.get() == Some(summary) {
                        let mouse = NativeMouseEvent {
                            input: AnchorMouseInput { shift, ..Default::default() },
                            detail: 0,
                        };
                        match (key, down) {
                            (0x0d, true) => merge(&mut result.outcome, activate_summary(doc, summary, mouse)),
                            (0x20, true) if !repeat => self.hold_space(doc, summary),
                            (0x20, false) if held == Some(summary) => {
                                merge(&mut result.outcome, activate_summary(doc, summary, mouse));
                            }
                            _ => {}
                        }
                    }
                    return result;
                }
                if let Some(node) = focused.filter(|&node| crate::mathml::action::takes_text(&doc.document, node)
                    && matches!(key, 0x08 | 0x0d | 0x20..=0x28 | 0x2e) && !ctrl && !alt) {
                    use crate::mathml::action::Edit;
                    if down && !result.outcome.prevented && doc.document.native_focus.get() == Some(node) {
                        let first = self.typed != Some(node);
                        match key {
                            0x08 => type_formula(doc, node, Edit::Back, first, &mut result.outcome),
                            0x2e => type_formula(doc, node, Edit::Clear, first, &mut result.outcome),
                            _ => {}
                        }
                        // The arrows and End go behind the text, so that more can follow.
                        if matches!(key, 0x08 | 0x23..=0x28 | 0x2e) { self.typed = Some(node); }
                    }
                    return result;
                }
                if let Some(toggle) = toggle {
                    if !result.outcome.prevented && doc.document.native_focus.get() == Some(toggle) {
                        match (key, down) {
                            (0x0d, true) if !repeat => press_toggle(doc, toggle, shift, &mut result.outcome),
                            (0x20, true) if !repeat => self.hold_space(doc, toggle),
                            (0x20, false) if held == Some(toggle) => press_toggle(doc, toggle, shift, &mut result.outcome),
                            _ => {}
                        }
                    }
                    return result;
                }
                if !down && !result.outcome.prevented {
                    // The space key clicks a control when it comes up.
                    if let Some(node) = held.filter(|&node| doc.document.native_focus.get() == Some(node) && takes_space(doc, node)) {
                        merge(&mut result.outcome, activate(doc, node, form.as_deref(), None, None, &mut result.effect));
                    }
                }
                if !down || result.outcome.prevented || alt {
                    return result;
                }
                if key == 0x0d && !repeat {
                    if let Some(link) = focused.filter(|&node| doc.document.native_focus.get() == Some(node)
                        && super::anchor::connected_anchor(&doc.document, node)
                        && super::anchor::address(&doc.document, node).is_some()) {
                        let input = AnchorMouseInput { ctrl, shift, ..Default::default() };
                        follow_link(doc, link, input, &mut result);
                        return result;
                    }
                }
                let focused = doc.document.native_focus.get();
                if ctrl && matches!(key,0x43|0x56|0x58) {
                    result.effect=self.begin_clipboard(doc,ticket,key).map(Effect::Clipboard);
                    return result;
                }
                if key == 0x09 && !ctrl {
                    let Some(TabOrder { generation, mut order, .. }) = tab_order else { return result; };
                    // The page can change after the frame that the user sees.
                    if !current(doc, generation) { order = order.kept(&doc.document, &doc.forms); }
                    let next = order.next_for_document(&doc.document, focused, shift);
                    let node = next.map(|s| s.node);
                    if node.is_some_and(|node| !crate::focusable::holds(&doc.document, &doc.forms, node)) {
                        return result;
                    }
                    if let Some(page) = &mut doc.scripting {
                        merge(
                            &mut result.outcome,
                            page.focus_transition(&mut doc.document, &mut doc.forms, focused, node),
                        );
                    } else {
                        crate::focusable::move_to(&doc.document, &mut doc.forms, node);
                    }
                    if focused != doc.document.native_focus.get() {
                        self.space = None;
                    }
                    result.effect = match next {
                        None => Some(Effect::Address),
                        Some(s) if !s.fixed => Some(Effect::Reveal(s.y, s.height)),
                        Some(_) => None,
                    };
                    return result;
                }
                if let Some(node) = focused.filter(|node| doc.forms.controls.contains_key(node)) {
                    if let Some(control) = doc.forms.controls.get_mut(&node) {
                        if matches!(control.kind, Kind::Text | Kind::TextArea) {
                            let shown = shown.as_ref().and_then(|layout| layout.controls.iter().find(|field| field.node == node));
                            let key = shown.map_or(key, |field| field.arrow(key));
                            let line = tab_order.as_ref().map(|order| order.line).or(shown.map(|field| field.rtl)).unwrap_or(Some(false));
                            match key {
                                0x23 | 0x24 if ctrl => control.value.move_to(if key == 0x24 { 0 } else { control.value.chars.len() }, shift),
                                0x23 | 0x24 | 0x26 | 0x28 if !ctrl && control.kind == Kind::TextArea => if let Some(field) = shown {
                                    super::textarea::row_key(&field.level(), &mut control.value, key, shift);
                                },
                                0x41 if ctrl => control.value.select_all(),
                                0x25 | 0x27 if ctrl => {
                                    let hidden = control.password;
                                    crate::text_line::word_key(&mut control.value, line, key, shift, hidden);
                                }
                                0x08 | 0x2e if ctrl => merge(
                                    &mut result.outcome,
                                    edited(doc, node, |c| c.value.delete_word(key == 0x2e, c.password)),
                                ),
                                0x25 | 0x27 if !ctrl => crate::text_line::arrow(
                                    &mut control.value, line, key == 0x27, shift),
                                0x24 if !ctrl && control.kind == Kind::Text => {
                                    control.value.move_to(0, shift)
                                }
                                0x23 if !ctrl && control.kind == Kind::Text => {
                                    control.value.move_to(control.value.chars.len(), shift)
                                }
                                0x08 if !ctrl => merge(
                                    &mut result.outcome,
                                    edited(doc, node, |c| c.value.backspace()),
                                ),
                                0x2e if !ctrl => merge(
                                    &mut result.outcome,
                                    edited(doc, node, |c| c.value.delete()),
                                ),
                                0x0d if !ctrl && control.kind == Kind::TextArea => merge(
                                    &mut result.outcome,
                                    edited(doc, node, |c| c.insert("\n")),
                                ),
                                0x0d if !ctrl => {
                                    if let Some(page) = &mut doc.scripting {
                                        page.begin_job();
                                        let told = page.commit_edit(&mut doc.document, &mut doc.forms, node);
                                        merge(&mut result.outcome, told.unwrap_or_default());
                                    } else { doc.forms.complete_edit(node); }
                                    if doc.document.native_focus.get() != Some(node) { return result; }
                                    if let Some(context) = form.as_deref() {
                                        match doc.forms.implicit_submitter(node) {
                                            Ok((_, Some(button))) => merge(
                                                &mut result.outcome,
                                                activate(
                                                    doc,
                                                    button,
                                                    Some(context),
                                                    None,
                                                    None,
                                                    &mut result.effect,
                                                ),
                                            ),
                                            Ok((owner, None)) => submit(
                                                doc,
                                                owner,
                                                None,
                                                context,
                                                &mut result.outcome,
                                                &mut result.effect,
                                            ),
                                            Err(error) => {
                                                result.effect = Some(Effect::Message(error))
                                            }
                                        }
                                    }
                                }
                                _ => {}
                            }
                        } else if !ctrl
                            && control.kind == Kind::Select
                            && matches!(key, 0x26 | 0x28 | 0x24 | 0x23)
                        {
                            if let Some(state) = &control.select {
                                let forward = matches!(key, 0x28 | 0x24);
                                let edge = matches!(key, 0x24 | 0x23);
                                let candidate = if forward {
                                    let first = if edge {
                                        0
                                    } else {
                                        state.selected.map_or(0, |i| i + 1)
                                    };
                                    (first..state.options.len())
                                        .find(|i| !state.options[*i].disabled)
                                } else {
                                    let end = if edge {
                                        state.options.len()
                                    } else {
                                        state.selected.unwrap_or(state.options.len())
                                    };
                                    (0..end).rev().find(|i| !state.options[*i].disabled)
                                };
                                if let Some(index) = candidate {
                                    choose(doc, node, index, &mut result.outcome);
                                }
                            }
                        } else if !ctrl && key == 0x20 && takes_space(doc, node) {
                            if !repeat { self.hold_space(doc, node); }
                        } else if !ctrl && matches!(key, 0x0d | 0x20) {
                            merge(
                                &mut result.outcome,
                                activate(doc, node, form.as_deref(), None, None, &mut result.effect),
                            );
                        }
                    }
                } else if if ctrl { matches!(key, 0x41 | 0x23..=0x28) } else { matches!(key, 0x20..=0x28) } {
                    result.effect = Some(Effect::Scroll { key, ctrl, shift });
                }
            }
            PageInput::Text { key, ch } => {
                if ch.is_control() {
                    return result;
                }
                if let Some(key) = key {
                    let Some(index) = self.text.iter().position(|(t, _, _)| *t == key) else {
                        return result;
                    };
                    let (_, chars, prevented) = &mut self.text[index];
                    let allowed = chars.pop_front() == Some(ch) && !*prevented;
                    if chars.is_empty() || !allowed {
                        self.text.remove(index);
                    }
                    if !allowed {
                        return result;
                    }
                }
                if let Some(node) = doc.document.native_focus.get() {
                    if crate::mathml::action::takes_text(&doc.document, node) {
                        let first = self.typed.replace(node) != Some(node);
                        type_formula(doc, node, crate::mathml::action::Edit::Insert(ch), first, &mut result.outcome);
                        return result;
                    }
                    let mut bytes = [0; 4];
                    result.outcome = edited(doc, node, |c| c.insert(ch.encode_utf8(&mut bytes)));
                }
            }
            PageInput::PickerKey { mut input, node } => {
                if doc.document.native_focus.get() != Some(node) {
                    return result;
                }
                input.target = Some(node);
                let (key, shift) = (input.key_code, input.shift);
                note_key(doc, &input);
                let animated = doc.document.press_animation_key(&input);
                if let Some(page) = &mut doc.scripting {
                    page.begin_job();
                    result.outcome = page.keyboard(&mut doc.document, &mut doc.forms, input);
                }
                result.outcome.layout_changed |= animated;
                if !result.outcome.prevented && doc.document.native_focus.get() == Some(node) {
                    result.effect = Some(Effect::PickerKey { node, key, shift });
                }
            }
            PageInput::Choose {
                node,
                index,
                option,
                generation,
            } => {
                if current(doc, generation)
                    && doc.document.native_focus.get() == Some(node)
                    && doc
                        .forms
                        .controls
                        .get(&node)
                        .filter(|c| !c.disabled)
                        .and_then(|c| c.select.as_ref())
                        .and_then(|s| s.options.get(index))
                        .is_some_and(|o| o.node == option && !o.disabled)
                {
                    choose(doc, node, index, &mut result.outcome);
                }
            }
            PageInput::Press {
                generation,
                mut target,
                rect,
                x,
                y,
                shift,
                button,
                pointer,
            } => {
                self.press = None;
                self.pressed = None;
                self.anchor = None;
                self.summary_press = None;
                self.label_focus = false;
                if !current(doc, generation) {
                    return result;
                }
                let Some(prevented) = self.mouse_down(doc, ticket, &mut target, pointer, &mut result.outcome)
                    else { return result; };
                if let Target::Link(node) = target {
                    if doc
                        .scripting
                        .as_ref()
                        .is_some_and(|page| page.has_navigation_request())
                        || !super::anchor::connected_anchor(&doc.document, node)
                    {
                        return result;
                    }
                    let Some(href) = super::anchor::address(&doc.document, node) else {
                        return result;
                    };
                    self.anchor = Some((
                        button,
                        href.to_owned(),
                        doc.document.attr(node, "download").map(str::to_owned),
                    ));
                }
                if button != 0 {
                    // Other buttons send their events and work only on links.
                    if pointer.is_some() || matches!(target, Target::Link(_)) { self.press = Some((ticket, target)); }
                    return result;
                }
                let previous = doc.document.native_focus.get();
                let next = match target {
                    Target::Control(node) => {
                        let Some(control) =
                            doc.forms.controls.get_mut(&node).filter(|c| c.focusable())
                        else {
                            return result;
                        };
                        let label_only = rect.is_none();
                        let Some(rect) = rect.filter(|r| r.node == node) else {
                            // A visible label can target a submitter without a
                            // painted box. Keep release matching, without focus.
                            if button == 0 && control.kind == Kind::Submit && label_only {
                                self.press = Some((ticket, target));
                            }
                            return result;
                        };
                        let clicks = pointer.map(|pointer| pointer.mouse.detail).filter(|&clicks| clicks > 1 && !shift);
                        let text = !prevented && matches!(control.kind, Kind::Text | Kind::TextArea);
                        // A field that the page has not painted only gets the focus.
                        if let Some(rect) = rect.on(self.field.as_ref()).filter(|_| text) {
                            if let Some(clicks) = clicks {
                                let place = super::field_character(&rect, control, x, y);
                                let hidden = control.password;
                                control.value.choose(place, clicks, hidden);
                            } else {
                                let pos = super::field_place(&rect, control, x, y);
                                control.value.move_to(pos, shift);
                            }
                        }
                        Some(node)
                    }
                    Target::Label { node, control } => {
                        if button == 0 && label_source(&doc.document, node, control).is_some() {
                            self.press = Some((ticket, target));
                            self.label_focus = rect.is_some_and(|r| r.node == control);
                        }
                        return result;
                    }
                    Target::Content(_) | Target::Link(_) | Target::Background => {
                        let owner = match target { Target::Content(node) | Target::Link(node) => Some(node), _ => None };
                        pointer.and_then(|pointer| pointer.node).or(owner)
                            .and_then(|node| crate::focusable::nearest(&doc.document, &doc.forms, node))
                    }
                };
                self.press = Some((ticket, target));
                if let Target::Content(node) = target {
                    self.summary_press = doc.document.disclosure_activation_target(node, || Ok(()))
                        .ok().flatten().map(|(summary, _)| summary);
                }
                if prevented {
                    result.effect = Some(Effect::KeepSelection);
                    return result;
                }
                if let Some(page) = &mut doc.scripting {
                    page.begin_job();
                    page.notify_user_activation();
                    merge(&mut result.outcome,
                        page.focus_transition(&mut doc.document, &mut doc.forms, previous, next));
                } else {
                    crate::focusable::move_to(&doc.document, &mut doc.forms, next);
                }
            }
            PageInput::Release {
                generation,
                press,
                target,
                form,
                image_point,
                pointer,
            } => {
                let summary_press = self.summary_press.take();
                let label_focus = std::mem::take(&mut self.label_focus);
                let pressed = self.press.take().filter(|(id, _)| *id == press).map(|(_, target)| target);
                if !current(doc, generation) {
                    return result;
                }
                let Some(click) = self.mouse_up(doc, press, pointer, &mut result.outcome) else { return result; };
                let Some(target) = pressed.and_then(|pressed| Self::joined_target(doc, pressed, target, click)) else {
                    pointer::plain_click(doc, click, &mut result.outcome);
                    pointer::double_click(doc, click, &mut result.outcome);
                    return result;
                };
                match target {
                    Target::Control(_) | Target::Label { .. } if pointer.is_some_and(|p| p.mouse.input.button != 0) => {
                        pointer::plain_click(doc, click, &mut result.outcome);
                    }
                    Target::Control(node) => {
                        merge(&mut result.outcome,
                            activate(doc, node, form.as_deref(), image_point, click, &mut result.effect));
                        pointer::double_click(doc, click, &mut result.outcome);
                    }
                    Target::Label { node, control } => {
                        let Some(label) = label_source(&doc.document, node, control) else { return result; };
                        if let Some(page) = &mut doc.scripting { page.begin_job(); page.notify_user_activation(); }
                        merge(&mut result.outcome, doc.scripting.as_mut().map_or_else(Outcome::default, |page|
                            page.dispatch_label_click(&mut doc.document, &mut doc.forms, node, control,
                                click.map(|(_, mouse)| mouse))));
                        if result.outcome.prevented
                            || doc.scripting.as_ref().is_some_and(|page| page.has_navigation_request())
                            || label_source(&doc.document, node, control) != Some(label)
                            || !doc.forms.controls.get(&control).is_some_and(|c| c.focusable()) {
                            return result;
                        }
                        let previous = doc.document.native_focus.get();
                        if label_focus {
                            if let Some(page) = &mut doc.scripting {
                                merge(&mut result.outcome, page.focus_transition(&mut doc.document, &mut doc.forms, previous, Some(control)));
                            } else { crate::focusable::move_to(&doc.document, &mut doc.forms, Some(control)); }
                        }
                        if doc.scripting.as_ref().is_some_and(|page| page.has_navigation_request())
                            || label_source(&doc.document, node, control) != Some(label) { return result; }
                        merge(&mut result.outcome, activate(doc, control, form.as_deref(), None, None, &mut result.effect));
                        pointer::double_click(doc, click, &mut result.outcome);
                    }
                    Target::Content(_) | Target::Background => {
                        let summary = click.filter(|_| pointer.is_some_and(|p| !p.moved && p.mouse.input.button == 0))
                            .and_then(|(node, mouse)| {
                                let (summary, _) = doc.document.disclosure_activation_target(node, || Ok(())).ok()??;
                                (summary_press == Some(summary)).then_some((node, mouse))
                            });
                        if let Some((node, mouse)) = summary {
                            if let Some(page) = &mut doc.scripting {
                                page.begin_job();
                            }
                            merge(&mut result.outcome, activate_summary(doc, node, mouse));
                        } else {
                            let toggle = click.filter(|_| pointer.is_some_and(|p| !p.moved && p.mouse.input.button == 0))
                                .and_then(|(node, _)| crate::mathml::action::toggle_at(&doc.document, node));
                            click_toggle(doc, toggle, click, &mut result.outcome);
                        }
                        pointer::double_click(doc, click, &mut result.outcome);
                    }
                    Target::Link(_) => {}
                }
            }
            PageInput::DragField {
                generation,
                press,
                node,
                rect,
                x,
                y,
            } => {
                if !current(doc, generation)
                    || self.pressed.is_some_and(|pressed| pressed.prevented)
                    || rect.node != node
                    || self.press != Some((press, Target::Control(node)))
                    || doc.document.native_focus.get() != Some(node)
                {
                    return result;
                }
                if let Some(control) = doc.forms.controls.get_mut(&node) {
                    let Some(rect) = rect.on(self.field.as_ref()) else { return result };
                    if !matches!(control.kind, Kind::Text | Kind::TextArea) { return result; }
                    let pos = super::field_place(&rect, control, x, y);
                    control.value.move_to(pos, true);
                    super::show_caret(&rect, control);
                }
            }
            PageInput::Anchor {
                generation,
                press,
                node,
                input,
                pointer,
            } => {
                if self.press.take() != Some((press, Target::Link(node)))
                    || !current(doc, generation)
                {
                    return result;
                }
                let Some((button, href, download)) = self.anchor.take() else {
                    return result;
                };
                if button != input.button
                    || !super::anchor::connected_anchor(&doc.document, node)
                    || super::anchor::address(&doc.document, node) != Some(&*href)
                    || doc.document.attr(node, "download") != download.as_deref()
                    || doc
                        .scripting
                        .as_ref()
                        .is_some_and(|p| p.has_navigation_request())
                {
                    return result;
                }
                let Some(click) = self.mouse_up(doc, press, pointer, &mut result.outcome) else { return result; };
                if !super::anchor::connected_anchor(&doc.document, node) { return result; }
                if let Some(page) = &mut doc.scripting {
                    page.begin_job();
                    let (hit, mouse) = click.unwrap_or((node, NativeMouseEvent { input, detail: 1 }));
                    merge(&mut result.outcome,
                        page.anchor_mouse_at(&mut doc.document, &mut doc.forms, node, hit, mouse));
                    if page.has_navigation_request() { return result; }
                }
                pointer::double_click(doc, click, &mut result.outcome);
                if result.outcome.prevented || doc.scripting.as_ref().is_some_and(|page| page.has_navigation_request()) {
                    return result;
                }
                if super::anchor::connected_anchor(&doc.document, node) {
                    if let Some(href) = super::anchor::address(&doc.document, node) {
                        result.effect = Some(Effect::Anchor {
                            href: href.to_owned(),
                            download: doc.document.attr(node, "download").map(str::to_owned),
                            input,
                        });
                    }
                }
            }
        }
        result
    }
}

#[derive(Default)]
pub(super) struct Frontend {
    hover: Option<(PageKey, u64, Option<u64>, Option<usize>)>,
    clipboard:Option<clipboard::Pending>,
    pub(super) translation: Option<Translation>,
    press: Option<(InputId, i32, i32, Target, u64, u8)>,
    pending_control_press: Option<(InputId, PendingControlHit)>,
    anchor_result: Option<PendingAnchor>,
    surrogate: Option<(InputId, u16)>,
    press_mouse: Option<AnchorMouseInput>,
    series: Option<Series>,
    selection_before: Option<(InputId, Option<super::Selection>)>,
    sequence: u64,
    keys_down: std::collections::HashMap<u32, PageKey>,
    pending: VecDeque<Request>,
    view: Option<(PageKey, u64, ShownView)>,
}

struct PendingAnchor {
    ticket: InputId,
    scope: std::rc::Rc<()>,
    source: crate::navigation::Location,
    ready: Option<Option<(String, Option<String>, super::anchor::AnchorTrigger)>>,
}
fn choose(doc: &mut PageDocument, node: usize, index: usize, out: &mut Outcome) {
    if doc.forms.select_option(node, index).unwrap_or(false) {
        doc.forms.show_validity(node);
        if let Some(page) = &mut doc.scripting {
            page.begin_job();
            page.invalidate_geometry();
        }
        merge(out, event(doc, node, "input", false));
        merge(out, event(doc, node, "change", false));
    }
}

impl App {
    #[cfg(test)]
    pub(crate) fn native_test_address_point(&self)->(i32,i32) {
        let (left,top,width,height)=self.address_shell_rect();
        (left+width/2,top+height/2)
    }
    pub(super) fn invalidate_native_input_view(&mut self) {
        self.revoke_native_password_fill();
        self.native_input.hover = None;
        if let Some((_, _, view)) = self.native_input.view.take() { self.leave_page_view(view); }
    }
    fn native_input_view(
        &mut self,
        page_key: PageKey,
    ) -> Option<ShownView> {
        let revision = self.native_input_frame()?.revision;
        if let Some((owner, view, live)) = &self.native_input.view {
            if *owner == page_key && *view == revision {
                return Some(*live);
            }
        }
        self.invalidate_native_input_view();
        let live = self.show_page_view()?;
        self.native_input.view = Some((page_key, revision, live));
        Some(live)
    }
    pub(super) fn native_input_pending(&self) -> bool {
        !self.native_input.pending.is_empty()
    }

    fn pointer_viewport(&self) -> PointerViewport {
        PointerViewport {
            width: self.width,
            height: self.height,
            top: self.content_top(),
            bottom: self.content_bottom(),
            scroll: self.scroll,
            scroll_x: self.scroll_x,
            zoom: self.zoom.to_bits(),
        }
    }

    fn validate_pending_control(&mut self, request: &mut Request, hit: PendingControlHit) -> bool {
        if !self.native_input_focused() { return false; }
        let Some(frame) = self.native_input_frame() else { return false; };
        if frame.revision != hit.revision || self.pointer_viewport() != hit.viewport
            || frame.dom_generation != hit.generation
        {
            return false;
        }
        let Some((_, Target::Control(node), page_y)) = self.input_target_in_frame(frame, hit.x, hit.y) else {
            return false;
        };
        if node != hit.node { return false; }
        let Some(current_rect) = frame.shown.control(node).filter(|rect| rect.image.is_none()) else {
            return false;
        };
        let hit_node = frame.shown.element_node_at(hit.x, page_y);
        match &mut request.action {
            PageInput::Press { rect, y, pointer, .. } => {
                *rect = Some(FieldPlace::of(&current_rect));
                *y = page_y;
                if let Some(pointer) = pointer { pointer.node = hit_node; }
            }
            PageInput::Release { form, pointer, .. } => {
                *form = self.native_form_context();
                if let Some(pointer) = pointer { pointer.node = hit_node; }
            }
            _ => return false,
        }
        let Some(view) = self.native_input_view(request.id.page_key) else { return false; };
        request.view = Some(view);
        request.pending_control = None;
        true
    }

    pub(super) fn pump_native_input(&mut self) -> bool {
        if self.native_navigation_pending() || self.beforeunload.is_some() { return false; }
        let Some(mut request) = self.native_input.pending.pop_front() else {
            return false;
        };
        let page_key = request.id.page_key;
        if self.native_page_key() != Some(page_key) || self.native_page.stopped_for_input() {
            self.native_input.pending.retain(|r| r.id.page_key != page_key);
            return true;
        }
        let held = request.pending_control;
        if let Some(hit) = held {
            // Only the already requested frame can authorize this gesture.
            // Keep later keyboard input behind it until that frame arrives.
            if self.native_input_focused() && self.native_input_frame().is_none()
                && self.pending_input_revision() == Some(hit.revision)
                && self.pointer_viewport() == hit.viewport
            {
                self.native_input.pending.push_front(request);
                return false;
            }
            if !self.validate_pending_control(&mut request, hit) {
                self.clear_native_press();
                self.native_input.pending.retain(|later| later.id.page_key != page_key);
                return true;
            }
        }
        let id = request.id;
        let held_press = held.is_some() && matches!(&request.action, PageInput::Press { .. });
        match self.try_native_page_command(Command::NativeInput(page_key, request)) {
            Ok(_) => {
                if held_press { self.selection = None; }
                if let Some(hit) = held.filter(|_| self.native_input.pending_control_press.is_some_and(|(press, _)| press == id)) {
                    self.native_input.pending_control_press = None;
                    if let Some((press, _, _, _, revision, _)) = &mut self.native_input.press {
                        if *press == id { *revision = hit.revision; }
                    }
                }
                true
            }
            Err((Refusal::Busy, Command::NativeInput(_, mut request))) => {
                if held.is_some() {
                    request.pending_control = held;
                    request.view = None;
                }
                self.native_input.pending.push_front(request);
                false
            }
            Err(_) => {
                self.native_input.pending.retain(|r| r.id.page_key != page_key);
                self.status = "Page input is unavailable.".into();
                true
            }
        }
    }
    fn enqueue_input(&mut self, page_key: PageKey, action: PageInput) -> Option<InputId> {
        self.enqueue_input_with_hit(page_key, action, None, None)
    }

    /// `place` is the page position of a press or release.
    fn enqueue_input_at(&mut self, page_key: PageKey, action: PageInput, place: (i32, i32)) -> Option<InputId> {
        self.enqueue_input_with_hit(page_key, action, None, Some(place))
    }

    fn enqueue_input_with_hit(
        &mut self, page_key: PageKey, action: PageInput, pending_control: Option<PendingControlHit>,
        place: Option<(i32, i32)>,
    ) -> Option<InputId> {
        self.native_input.pending.retain(|r| r.id.page_key == page_key);
        if self.native_page_key() != Some(page_key) || self.native_page.stopped_for_input() {
            return None;
        }
        let Some(sequence) = self.native_input.sequence.checked_add(1) else {
            self.error("Page input identity exhausted.".into());
            return None;
        };
        let id = InputId { page_key, sequence };
        let view = match &action {
            _ if pending_control.is_some() => None,
            PageInput::Hover { .. }
            | PageInput::Press { .. }
            | PageInput::Release { .. }
            | PageInput::Anchor { .. }
            | PageInput::DragField { .. }
            | PageInput::Key(KeyboardInput { key_code: 0x0d | 0x20, .. }, Some(_), _)
            | PageInput::Key(_, _, Some(_)) => Some(self.native_input_view(page_key)?),
            _ => None,
        };
        let background = place.and_then(|(x, y)| {
            self.native_input_frame().filter(|frame| !frame.paint_refused).map(|frame| BackgroundHit {
                revision: frame.revision, scroll: frame.scroll, scroll_x: frame.scroll_x,
                element: frame.shown.element_node_at(x, y), x, y,
            })
        });
        let request = Request { id, action, view, pending_control, background };
        let pending = if pending_control.is_none() && self.native_input.pending.is_empty() && !self.native_navigation_pending() {
            match self.try_native_page_command(Command::NativeInput(page_key, request)) {
                Ok(_) => None,
                Err((Refusal::Busy, Command::NativeInput(_, request))) => Some(request),
                Err(_) => {
                    self.status = "Page input is unavailable.".into();
                    return None;
                }
            }
        } else {
            Some(request)
        };
        if let Some(request) = pending {
            if request.is_hover() && self.native_input.pending.back().is_some_and(Request::is_hover) {
                self.native_input.pending.pop_back();
            }
            if let PageInput::DragField { press, .. } = &request.action {
                if self.native_input.pending.back().is_some_and(|last|matches!(&last.action,PageInput::DragField{press:before,..}if before==press)){
                    self.native_input.pending.pop_back();
                }
            }
            if self.native_input.pending.len() == MAX_PENDING_INPUT
                || self.native_input.pending.try_reserve(1).is_err()
            {
                self.status = "The page input queue is full. Try the input again.".into();
                return None;
            }
            self.native_input.pending.push_back(request);
            (self.wake)();
        }
        self.native_input.sequence = sequence;
        Some(id)
    }
    pub(super) fn native_input_focused(&self) -> bool {
        self.native_page_active()
            && self.view == View::Page
            && !self.menu
            && self.browser_panel.is_none()
            && !self.downloads_open()
            && !self.bookmark_popup_open()
            && self.chrome.focus.is_none()
            && !self.inspector.focused
            && matches!(self.focus, Focus::Page | Focus::Control(_))
    }

    pub(super) fn native_key_event(&mut self, input: KeyboardInput) -> (PlatformAction, bool) {
        let down = input.down;
        let code = input.key_code;
        if down {self.invalidate_platform_requests();}
        let clipboard=down && input.ctrl && !input.alt && !input.meta && matches!(code,0x43|0x56|0x58);
        let source = if down {
            self.resume_for_native_input()
        } else {
            self.native_input
                .keys_down
                .remove(&code)
                .filter(|old| Some(*old) == self.native_page_key())
        };
        let Some(page_key) = source else {
            return (PlatformAction::None, down);
        };
        let units = expected_text(&input).map(|key| key.encode_utf16().collect());
        let tab_order = if down && input.key_code == 0x09 || matches!(input.key_code, 0x0d | 0x20 | 0x25 | 0x27) {
            self.native_input_frame().or_else(|| self.native_page_frame().filter(|_| code == 0x09)).map(|f| TabOrder {
                generation: f.dom_generation,
                order: f.input_focus.clone(),
                active_summary: f.native_focus.filter(|node| f.shown.summaries.contains(node)),
                line: f.native_focus.and_then(|node| f.shown.control(node)).map_or(Some(false), |control| control.rtl),
            })
        } else {
            None
        };
        let form = if down && input.key_code == 0x0d || input.key_code == 0x20 {
            self.native_form_context()
        } else {
            None
        };
        let action = if let Some(popup) = self.select_popup.filter(|_| {
            down && !input.ctrl
                && !input.alt
                && matches!(code, 0x1b | 0x26 | 0x28 | 0x24 | 0x23 | 0x0d | 0x20)
        }) {
            PageInput::PickerKey {
                node: popup.node,
                input,
            }
        } else {
            PageInput::Key(input, tab_order, form)
        };
        // Whether a link has the focus is known on the page side.
        let opens = down && code == 0x0d && matches!(action, PageInput::Key(..))
            && self.native_input_frame().is_none_or(|frame| frame.input_control.is_none());
        match self.enqueue_input(page_key, action) {
            Some(key) => {
                if opens {
                    self.native_input.anchor_result = Some(PendingAnchor {
                        ticket: key, scope: self.platform_request_scope.clone(), source: self.location.clone(), ready: None,
                    });
                }
                if clipboard{self.native_input.clipboard=Some(clipboard::Pending::new(key,self.platform_request_scope.clone()));}
                if down {
                    self.native_input
                        .keys_down
                        .retain(|_, previous| *previous == page_key);
                    if self.native_input.keys_down.len() < MAX_PENDING_INPUT {
                        self.native_input.keys_down.insert(code, page_key);
                    }
                    self.native_input.translation = units.map(|units| Translation { key, units });
                }
                (PlatformAction::None, false)
            }
            None => (PlatformAction::None, down),
        }
    }

    pub(crate) fn take_native_translation(&mut self) -> Option<Translation> {
        self.native_input.translation.take()
    }

    pub(crate) fn native_key_unit(&mut self, key: InputId, unit: u16) {
        if self.native_page_key() != Some(key.page_key) || !self.native_input_focused() {
            return;
        }
        if (0xd800..=0xdbff).contains(&unit) {
            self.native_input.surrogate = Some((key, unit));
            return;
        }
        let high = self.native_input.surrogate.take();
        let code = if (0xdc00..=0xdfff).contains(&unit) {
            let Some((source, high)) = high else { return };
            if source != key {
                return;
            }
            0x10000 + ((u32::from(high) - 0xd800) << 10) + u32::from(unit) - 0xdc00
        } else {
            u32::from(unit)
        };
        if let Some(ch) = char::from_u32(code) {
            self.submit_native_character(Some(key), ch);
        }
    }

    pub(super) fn submit_native_character(&mut self, key: Option<InputId>, ch: char) -> bool {
        if !self.native_input_focused() {
            return false;
        }
        if !ch.is_control() {
            let source = match key {
                Some(k) => self.native_page_key().filter(|o| *o == k.page_key),
                None => self.resume_for_native_input(),
            };
            if let Some(page_key) = source {
                self.enqueue_input(page_key, PageInput::Text { key, ch });
            }
        }
        true
    }

    fn displayed_input_target(&self, x: i32, y: i32) -> Option<(Option<u64>, Target, i32)> {
        self.input_target_in_frame(self.native_input_frame()?, x, y)
    }

    fn input_target_in_frame(
        &self, frame: &super::page_presentation::NativePageFrame, x: i32, y: i32,
    ) -> Option<(Option<u64>, Target, i32)> {
        if y < self.content_top() || y >= self.content_bottom() {
            return None;
        }
        let page_y = y - self.content_top() + frame.scroll;
        Some((frame.dom_generation, pointer::target_at(&frame.shown, x, page_y), page_y))
    }

    fn hold_native_control_press(&mut self, page_key: PageKey, x: i32, y: i32, shift: bool) {
        let Some(revision) = self.pending_input_revision() else { return; };
        let Some(frame) = self.native_page_frame().filter(|frame| {
            frame.revision < revision && frame.scroll == self.scroll && frame.scroll_x == self.scroll_x
        }) else { return; };
        let Some((generation, Target::Control(node), page_y)) = self.input_target_in_frame(frame, x, y) else {
            return;
        };
        if frame.shown.control(node).is_none_or(|rect| rect.image.is_some()) {
            return;
        }
        let hit = PendingControlHit { revision, generation, node, x, y, viewport: self.pointer_viewport() };
        let target = Target::Control(node);
        let pointer = Some(self.press_pointer(None, x, y, shift, 0));
        let press = PageInput::Press { generation, target, rect: None, x, y: page_y, shift, button: 0, pointer };
        if let Some(id) = self.enqueue_input_with_hit(page_key, press, Some(hit), None) {
            self.native_input.pending_control_press = Some((id, hit));
            self.native_input.press = Some((id, x, y, target, revision, 0));
        }
    }

    pub(super) fn native_content_hover(&mut self, node: Option<usize>) -> bool {
        let Some(frame) = self.native_input_frame() else { return false };
        let (revision, generation) = (frame.revision, frame.dom_generation);
        let Some(page_key) = self.native_page_key() else { return false };
        let key = (page_key, revision, generation, node);
        if self.native_input.hover == Some(key) { return false; }
        if self.enqueue_input(page_key, PageInput::Hover { generation, node }).is_none() {
            return false;
        }
        self.native_input.hover = Some(key);
        true
    }

    pub(super) fn native_content_press(&mut self, x: i32, y: i32, shift: bool) -> bool {
        if self.view != View::Page || !self.native_page_active() {
            return false;
        }
        self.clear_native_press();
        self.focus = Focus::Page;
        self.chrome.focus = None;
        self.drag = Drag::None;
        let Some(page_key) = self.resume_for_native_input() else {
            return true;
        };
        let Some((generation, target, page_y)) = self.displayed_input_target(x, y) else {
            self.hold_native_control_press(page_key, x, y, shift);
            return true;
        };
        let rect = match target {
            Target::Control(node) | Target::Label { control: node, .. } => self
                .native_input_frame()
                .and_then(|frame| {
                    frame.shown.control(node)
                })
                .map(|rect| FieldPlace::of(&rect)),
            _ => None,
        };
        let Some(revision) = self.native_input_frame().map(|f| f.revision) else {
            return true;
        };
        let node = self.native_input_frame().and_then(|frame| frame.shown.element_node_at(x, page_y));
        let press = PageInput::Press {
            generation,
            target,
            rect,
            x,
            y: page_y,
            shift,
            button: 0,
            pointer: Some(self.press_pointer(node, x, y, shift, 0)),
        };
        if let Some(ticket) = self.enqueue_input_at(page_key, press, (x, page_y)) {
            self.native_input.press = Some((ticket, x, y, target, revision, 0));
            self.native_input.selection_before = Some((ticket, self.selection));
            if matches!(target, Target::Control(_) | Target::Label { .. }) {
                self.selection = None;
            } else {
                if let Some(point) = self.point_at(x, y) {
                    let start = if shift {
                        self.selection.map(|s| s.start).unwrap_or(point)
                    } else {
                        point
                    };
                    self.selection = Some(super::Selection { start, end: point });
                }
                if let Some(chosen) = self.choosing(shift).and_then(|clicks| self.chosen_text(x, y, clicks)) {
                    self.selection = Some(chosen);
                }
                let href = self
                    .native_input_frame()
                    .and_then(|frame| frame.shown.link_at(x, page_y))
                    .map(str::to_owned);
                if !shift {
                    if let Some(href) = &href {
                        self.arm_page_bookmark_drag(href, x, y);
                    }
                }
                self.drag = Drag::Text {
                    x,
                    y,
                    href,
                    moved: shift,
                };
            }
        }
        true
    }

    pub(super) fn native_content_move(&mut self, x: i32, y: i32) -> bool {
        let Some((press, _, _, Target::Control(node), revision, 0)) = self.native_input.press
        else {
            return false;
        };
        if self.native_page_key() != Some(press.page_key) || self.keeps_choice(x, y) {
            return true;
        }
        let Some(frame) = self.native_input_frame().filter(|f| f.revision == revision) else {
            return true;
        };
        let Some(rect) = frame.shown.control(node) else {
            return true;
        };
        let input = PageInput::DragField {
            generation: frame.dom_generation,
            press,
            node,
            rect: FieldPlace::of(&rect),
            x,
            y: y.saturating_sub(self.content_top())
                .saturating_add(frame.scroll),
        };
        self.enqueue_input(press.page_key, input);
        true
    }

    pub(super) fn native_content_release(
        &mut self, x: i32, y: i32, mouse: Option<AnchorMouseInput>, moved: bool,
    ) -> bool {
        let Some((press, start_x, start_y, _, revision, button)) = self.native_input.press.take() else {
            return false;
        };
        if !self.send_native_release(press, (start_x, start_y), revision, button, x, y, mouse, moved) {
            self.enqueue_input(press.page_key, PageInput::Lift);
        }
        true
    }

    /// False means that the page cannot hear of the release.
    #[allow(clippy::too_many_arguments)]
    fn send_native_release(
        &mut self, press: InputId, (start_x, start_y): (i32, i32), revision: u64, button: u8,
        x: i32, y: i32, mouse: Option<AnchorMouseInput>, moved: bool,
    ) -> bool {
        let held = self.native_input.pending_control_press.take().filter(|(id, _)| *id == press);
        let moved = moved || x.abs_diff(start_x) > 4 || y.abs_diff(start_y) > 4;
        let inside = y >= self.content_top() && y < self.content_bottom();
        let node = self.native_input_frame().filter(|_| inside).and_then(|frame|
            frame.shown.element_node_at(x, y - self.content_top() + frame.scroll));
        let pointer = mouse.filter(|input| input.button == button)
            .and_then(|input| self.release_pointer(node, x, y, input, moved));
        self.drag = Drag::None;
        if self.native_page_key() != Some(press.page_key) || self.view != View::Page {
            return false;
        }
        if let Some((_, mut hit)) = held {
            let same_control = self.native_page_frame().is_some_and(|frame| {
                self.pointer_viewport() == hit.viewport && matches!(self.input_target_in_frame(frame, x, y),
                    Some((generation, Target::Control(node), _)) if generation == hit.generation && node == hit.node)
            });
            if same_control {
                hit.x = x;
                hit.y = y;
                let release = PageInput::Release {
                    generation: hit.generation, press, target: Target::Control(hit.node),
                    form: None, image_point: None, pointer,
                };
                self.enqueue_input_with_hit(press.page_key, release, Some(hit), None);
            }
            return same_control;
        }
        if self
            .native_input_frame()
            .is_none_or(|frame| frame.revision != revision)
        {
            return false;
        }
        if let Some((generation, target, page_y)) = self.displayed_input_target(x, y) {
            let form = if matches!(target, Target::Control(_) | Target::Label { .. }) {
                self.native_form_context()
            } else {
                None
            };
            let image_point = if let Target::Control(node) = target {
                self.native_input_frame()
                    .and_then(|frame| frame.shown.control(node))
                    .and_then(|r| {
                        let image = r.image?;
                        crate::paint::ClipRect::new(r.x, r.y, r.width, r.height)
                            .contains(x, page_y)
                            .then(|| {
                                let zoom = f64::from(self.zoom);
                                (
                                    ((f64::from(x) - f64::from(r.x) - f64::from(image.0)) / zoom)
                                        as i32,
                                    ((f64::from(page_y) - f64::from(r.y) - f64::from(image.1))
                                        / zoom) as i32,
                                )
                            })
                    })
            } else {
                None
            };
            let release = PageInput::Release {
                generation,
                press,
                target,
                form,
                image_point,
                pointer,
            };
            return self.enqueue_input_at(press.page_key, release, (x, page_y)).is_some();
        }
        if pointer.is_some() {
            // The window holds the mouse, so a release outside of the page
            // still ends the press. The root element receives it.
            let generation = self.native_input_frame().and_then(|frame| frame.dom_generation);
            let release = PageInput::Release {
                generation, press, target: Target::Background, form: None, image_point: None, pointer,
            };
            return self.enqueue_input_at(press.page_key, release, pointer::OUTSIDE).is_some();
        }
        false
    }

    /// Another part of the window took the release, as the bookmarks do with a
    /// link that is dragged to them.
    pub(super) fn end_unreleased_press(&mut self) {
        if let Some((press, ..)) = self.native_input.press.take() { self.enqueue_input(press.page_key, PageInput::Lift); }
    }

    /// A press ends without a release, as when the window loses the mouse. A
    /// held space key ends in the same way.
    pub(super) fn clear_native_press(&mut self) {
        let pressed = self.native_input.press.take().map(|(press, ..)| press.page_key)
            .or_else(|| self.native_input.keys_down.get(&0x20).copied());
        self.native_input.pending_control_press = None;
        if let Some(id) = self.native_input.pending.iter().find(|request| request.pending_control.is_some()).map(|request| request.id) {
            self.native_input.pending.retain(|request| request.id.page_key != id.page_key || request.id.sequence < id.sequence);
        }
        if let Some(page_key) = pressed.filter(|&page_key| self.native_page_key() == Some(page_key)) {
            self.enqueue_input(page_key, PageInput::Lift);
        }
    }

    fn native_form_context(&self) -> Option<Box<FormContext>> {
        let frame = self.native_input_frame()?;
        Some(Box::new(FormContext {
            current: self.location.clone(),
            base: self.base_location.clone(),
            policy: self.document_policy.clone(),
            home_search: self.home_search_authorized(),
            generation: frame.dom_generation,
            visible: (!frame.visible_password_controls.is_empty()
                && self.profile.path().is_some()
                && crate::password_security::available())
            .then(|| frame.visible_password_controls.clone()),
        }))
    }
    pub(super) fn native_picker(&self, node: usize) -> Option<&Picker> {
        self.native_input_frame()?
            .picker
            .as_ref()
            .filter(|p| p.node == node)
    }
    pub(super) fn native_choose_option(&mut self, node: usize, index: usize) -> bool {
        if !self.native_page_active() {
            return false;
        }
        let Some(page_key) = self.native_page_key() else {
            return true;
        };
        let Some(picker) = self.native_picker(node) else {
            return true;
        };
        let Some((_, option)) = picker
            .rows
            .iter()
            .flatten()
            .find(|(i, _)| *i == index)
            .copied()
        else {
            return true;
        };
        let input = PageInput::Choose {
            node,
            index,
            option,
            generation: picker.generation,
        };
        self.enqueue_input(page_key, input);
        true
    }

    pub(super) fn native_middle_press(&mut self, x: i32, y: i32) {
        if self.menu
            || self.browser_panel.is_some()
            || self.downloads_open()
            || self.bookmark_popup_open()
            || self.select_popup.is_some()
            || self.view != View::Page
            || self.media_hit(x, y).is_some()
            || x < 0
            || x >= self.width
            || (x >= self.width - 12 && self.has_scrollbar())
        {
            return;
        }
        let Some(page_key) = self.resume_for_native_input() else {
            return;
        };
        let Some((generation, target, page_y)) = self.displayed_input_target(x, y) else {
            return;
        };
        let Some((revision, node)) = self.native_input_frame()
            .map(|frame| (frame.revision, frame.shown.element_node_at(x, page_y))) else {
            return;
        };
        let input = PageInput::Press {
            generation,
            target,
            rect: None,
            x,
            y: page_y,
            shift: false,
            button: 1,
            pointer: Some(self.press_pointer(node, x, y, false, 1)),
        };
        if let Some(ticket) = self.enqueue_input_at(page_key, input, (x, page_y)) {
            self.native_input.press = Some((ticket, x, y, target, revision, 1));
        }
    }

    pub(super) fn native_anchor_release(
        &mut self,
        x: i32,
        y: i32,
        moved: bool,
        input: AnchorMouseInput,
    ) -> bool {
        let Some((press, start_x, start_y, Target::Link(node), revision, button)) =
            self.native_input.press
        else {
            return false;
        };
        self.native_input.press = None;
        self.drag = Drag::None;
        if !self.send_native_anchor(press, node, moved, (start_x, start_y), revision, button, (x, y), input) {
            self.enqueue_input(press.page_key, PageInput::Lift);
        }
        true
    }

    /// False means that the page cannot hear of the release.
    #[allow(clippy::too_many_arguments)]
    fn send_native_anchor(
        &mut self, press: InputId, node: usize, moved: bool, (start_x, start_y): (i32, i32), revision: u64, button: u8,
        (x, y): (i32, i32), mut input: AnchorMouseInput,
    ) -> bool {
        if moved
            || x.abs_diff(start_x) > 4
            || y.abs_diff(start_y) > 4
            || input.button != button
            || !input.screen_x.is_finite()
            || !input.screen_y.is_finite()
            || self.native_page_key() != Some(press.page_key)
            || self
                .native_input_frame()
                .is_none_or(|f| f.revision != revision)
        {
            return false;
        }
        let Some((generation, Target::Link(current), page_y)) = self.displayed_input_target(x, y) else {
            return false;
        };
        if current != node {
            return false;
        }
        input.client_x = f64::from(x) / f64::from(self.zoom);
        input.client_y = f64::from(y - self.content_top()) / f64::from(self.zoom);
        let hit = self.native_input_frame().and_then(|frame| frame.shown.element_node_at(x, page_y));
        let command = PageInput::Anchor {
            generation,
            press,
            node,
            input,
            pointer: self.release_pointer(hit, x, y, input, false),
        };
        let Some(ticket) = self.enqueue_input_at(press.page_key, command, (x, page_y)) else { return false };
        self.observe_link_hit(x, y, page_y, Some(node), true);
        self.native_input.anchor_result = Some(PendingAnchor {
            ticket,
            scope: self.platform_request_scope.clone(),
            source: self.location.clone(),
            ready: None,
        });
        true
    }
    pub(super) fn native_anchor_ticket(&self) -> Option<InputId> {
        self.native_input.anchor_result.as_ref().map(|p| p.ticket)
    }
    pub(super) fn queue_native_context_link(&mut self,page_key:PageKey,generation:Option<u64>,node:usize,href:String)->Option<InputId>{
        let ticket=self.enqueue_input(page_key,PageInput::ContextLink{generation,node,href})?;
        self.native_input.anchor_result=Some(PendingAnchor{ticket,scope:self.platform_request_scope.clone(),source:self.location.clone(),ready:None});
        Some(ticket)
    }
    pub(super) fn take_native_anchor_default(
        &mut self,
        ticket: InputId,
    ) -> Option<Option<super::anchor::AnchorDefault>> {
        let pending = self.native_input.anchor_result.as_ref()?;
        if pending.ticket != ticket {
            return Some(None);
        }
        if self.native_page_key() != Some(ticket.page_key)
            || self.view != View::Page
            || self.location != pending.source
            || !std::rc::Rc::ptr_eq(&pending.scope, &self.platform_request_scope)
        {
            self.native_input.anchor_result = None;
            return Some(None);
        }
        pending.ready.as_ref()?;
        let ready = self.native_input.anchor_result.take()?.ready?;
        let Some((href, download, input)) = ready else {
            return Some(None);
        };
        Some(
            match self.anchor_default_href(
                href,
                download,
                input,
            ) {
                Ok(default) => Some(default),
                Err(error) => {
                    self.anchor_default_error(error);
                    None
                }
            },
        )
    }

    pub(super) fn apply_native_input_result(&mut self, ticket: Ticket, mut result: InputResult) {
        if self.native_page_key() != Some(ticket.page_key) {
            return;
        }
        if let Some(pending) = self
            .native_input
            .anchor_result
            .as_mut()
            .filter(|p| Some(p.ticket) == result.id)
        {
            pending.ready = Some(match result.effect.take() {
                Some(Effect::Anchor {
                    href,
                    download,
                    input,
                }) => Some((href, download, super::anchor::AnchorTrigger::Pointer(input))),
                Some(Effect::ContextLink{href,download})=>Some((href,download,super::anchor::AnchorTrigger::Context)),
                // A key can do something else than open a link.
                other => { result.effect = other; None }
            });
            if result.effect.is_none() { return; }
        }
        match result.effect {
            Some(Effect::Clipboard(offer))=>self.accept_worker_clipboard(result.id,offer),
            Some(Effect::Anchor { .. }|Effect::ContextLink{..}) => {}
            Some(Effect::OpenPicker(node)) => {
                if let Some(picker) = self
                    .native_picker(node)
                    .filter(|_| self.native_input_focused())
                {
                    self.select_popup = Some(super::SelectPopup {
                        node,
                        first: 0,
                        wheel_remainder: 0,
                        highlighted: picker.highlighted,
                    });
                    self.keep_select_highlight_visible();
                    self.request_native_presentation();
                }
            }
            Some(Effect::PickerKey { node, key, shift }) => {
                if self.select_popup.is_some_and(|popup| popup.node == node)
                    && self.native_picker(node).is_some()
                {
                    self.key_default(key, false, shift, false);
                    self.request_native_presentation();
                }
            }
            Some(Effect::Message(error)) => self.error(error),
            Some(Effect::Validation(Some(message))) => {
                self.error(message);
                self.validation_status = Some((self.script_epoch, self.status.clone()));
            }
            Some(Effect::Validation(None)) => self.apply_validation_report(None),
            Some(Effect::HomeSearch { current, input }) => self.apply_home_search(&current, &input),
            Some(Effect::Submit(form)) => {
                if form.current != self.location {
                    return;
                }
                if let Err(error) = self
                    .document_policy
                    .allows_form_action(&form.submission.location)
                {
                    self.error(error);
                    return;
                }
                let candidate = self.password_offer_of_page(form.candidate);
                self.apply_validation_report(None);
                self.drag = Drag::None;
                self.start_native_form_request(
                    form.submission.location,
                    form.submission.request,
                    self.document_policy.clone(),
                );
                self.queue_password_offer(candidate);
            }
            Some(Effect::KeepSelection) => self.keep_selection(result.id),
            Some(Effect::Address) if self.native_input_focused() => self.focus_address(),
            Some(Effect::Reveal(top, height)) if self.native_input_focused() => {
                if top < self.scroll {
                    self.scroll_for_user(top);
                } else if top.saturating_add(height)
                    > self.scroll.saturating_add(self.viewport_height())
                {
                    self.scroll_for_user(
                        top.saturating_add(height)
                            .saturating_sub(self.viewport_height()),
                    );
                }
            }
            Some(Effect::Address | Effect::Reveal(..)) => {}
            // The keys of the media controls come before those of the page view.
            Some(Effect::Scroll { key: key @ (0x20 | 0x25 | 0x27), ctrl: false, .. }) if self.media_key(key) => {}
            Some(Effect::Scroll { key, ctrl, shift }) if self.native_input_focused() && self.selection_key(key, ctrl, shift) => {}
            Some(Effect::Scroll { ctrl: true, key: 0x25..=0x28 | 0x41, .. }) => {}
            Some(Effect::Scroll { key, shift, .. }) => match key {
                0x26 => self.scroll_by(-24),
                0x28 => self.scroll_by(24),
                0x21 => self.scroll_by(24 - self.viewport_height()),
                0x22 => self.scroll_by(self.viewport_height() - 24),
                0x20 => self.scroll_by((self.viewport_height() - 24) * if shift { -1 } else { 1 }),
                0x24 => self.scroll_to(0),
                0x23 => self.scroll_to(self.max_scroll()),
                _ => {}
            },
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::session::{Limits, Session};

    pub(super) fn owner() -> PageKey {
        let session = Session::adopt(Box::new(App::new()), Limits::default())
            .map_err(|(_, e)| e)
            .unwrap();
        let window = session.window_ids().next().unwrap();
        PageKey {
            tab: session.active(window).unwrap().unwrap(),
            document: 1,
            generation: 1,
        }
    }

    #[test]
    fn input_indeterminate_native_page_activation_clears_and_canceled_activation_restores_both_flags() {
        let document = crate::html::parse_loaded_document_with_scripting(
            "<!doctype html><input id=box type=checkbox><input id=other type=checkbox>",
            true, &|| Ok(())
        ).unwrap();
        let mut doc = PageDocument::new(document);
        let node = |id| (0..doc.document.nodes.len()).find(|&n| doc.document.attr(n,"id")==Some(id)).unwrap();
        let (box_node, other) = (node("box"), node("other"));
        let script = crate::loader::Script { node:0, label:"Mixed checkbox listeners".into(), source:r#"
            var box=document.getElementById('box'),other=document.getElementById('other'),round=0,events='';
            box.indeterminate=true;
            box.onclick=function(e){
                if(!e.isTrusted||box.indeterminate||!box.checked)throw 'preactivation flags';
                if(round++===0){other.indeterminate=true;other.checked=true;e.preventDefault();}
                events+='click;';
            };
            box.oninput=function(){events+='input;';};
            box.onchange=function(){events+='change;';};
        "#.into() };
        assert_eq!(doc.turn().start_before_load(crate::scripting::Page::new(), &[script], &crate::csp::PolicySet::default()).errors,0);
        let mut effect=None;
        let canceled=activate(&mut doc,box_node,None,None,None,&mut effect);
        assert!(canceled.prevented);
        assert_eq!(canceled.errors,0);
        assert!(!doc.forms.controls[&box_node].checked);
        assert!(doc.forms.controls[&box_node].indeterminate);
        assert!(doc.forms.controls[&other].checked && doc.forms.controls[&other].indeterminate);
        assert!(effect.is_none());
        let accepted=activate(&mut doc,box_node,None,None,None,&mut effect);
        assert!(!accepted.prevented);
        assert_eq!(accepted.errors,0);
        assert!(doc.forms.controls[&box_node].checked);
        assert!(!doc.forms.controls[&box_node].indeterminate);
        let result=doc.scripting.as_mut().unwrap().console_eval(&mut doc.document,&mut doc.forms,
            "if(events!=='click;click;input;change;')throw 'activation event order';");
        assert_eq!(result.errors,0,"{}",doc.scripting.as_ref().unwrap().report());
    }

    #[test]
    fn native_submit_label_requires_a_matching_primary_release_without_moving_focus() {
        let document = crate::html::parse_loaded_document_with_scripting(
            "<!doctype html><label for=go>Go</label><input id=go type=submit style='width:0;height:0'>",
            true, &|| Ok(())).unwrap();
        let mut doc = PageDocument::new(document);
        let node = (0..doc.document.nodes.len()).find(|&n| doc.document.attr(n, "id") == Some("go")).unwrap();
        let script = crate::loader::Script {
            node: 0, label: "Submit label".into(), source: r#"
                var count=0;
                document.getElementById('go').onclick=function(e){
                    if(!e.isTrusted)throw 'untrusted click';
                    document.title='Visit '+(++count);
                };
                document.title='Waiting';
            "#.into(),
        };
        assert_eq!(doc.turn().start_before_load(
            crate::scripting::Page::new(), &[script], &crate::csp::PolicySet::default(),
        ).errors, 0);
        let page_key = owner();
        let id = |sequence| InputId { page_key, sequence };
        let mut state = InputState::default();
        for (sequence, button, target, expected) in [
            (1, 0, Target::Background, "Waiting"),
            (3, 1, Target::Control(node), "Waiting"),
            (5, 0, Target::Control(node), "Visit 1"),
        ] {
            let generation = doc.scripting.as_ref().unwrap().dom_commit_generation();
            state.execute(&mut doc, id(sequence), PageInput::Press {
                generation, target: Target::Control(node), rect: None,
                x: 0, y: 0, shift: false, button, pointer: None,
            });
            assert_ne!(doc.document.native_focus.get(), Some(node));
            let result = state.execute(&mut doc, id(sequence + 1), PageInput::Release {
                generation, press: id(sequence), target, form: None, image_point: None,
                pointer: None,
            });
            assert_eq!(result.outcome.errors, 0);
            assert_eq!(doc.document.title, expected);
        }
    }

    #[test]
    fn native_page_link_release_dispatches_mouse_once_and_reads_the_live_callback_default() {
        let html = "<!doctype html><a href='/before' id='link'>Go</a>";
        let document =
            crate::html::parse_loaded_document_with_scripting(html, true, &|| Ok(())).unwrap();
        let mut doc = PageDocument::new(document);
        let node = (0..doc.document.nodes.len())
            .find(|&n| doc.document.attr(n, "id") == Some("link"))
            .unwrap();
        let script=crate::loader::Script{node:0,label:"Click listener".into(),source:
            "var a=document.getElementById('link');a.onclick=function(e){if(!e.isTrusted||!e.ctrlKey||e.screenX!==73)throw 'wrong gesture';a.setAttribute('href','/after');document.title='clicked';};a.addEventListener('auxclick',function(e){document.title='cancelled';e.preventDefault();});".into()};
        assert_eq!(
            doc.turn()
                .start_before_load(
                    crate::scripting::Page::new(),
                    &[script],
                    &crate::csp::PolicySet::default()
                )
                .errors,
            0
        );
        let page_key = owner();
        let mut state = InputState::default();
        for (sequence, button) in [(1, 0), (4, 1)] {
            let press = InputId { page_key, sequence };
            let generation = doc.scripting.as_ref().unwrap().dom_commit_generation();
            state.execute(
                &mut doc,
                press,
                PageInput::Press {
                    generation,
                    target: Target::Link(node),
                    rect: None,
                    x: 20,
                    y: 20,
                    shift: false,
                    button,
                    pointer: None,
                },
            );
            let generation = doc.scripting.as_ref().unwrap().dom_commit_generation();
            let input = AnchorMouseInput {
                button,
                ctrl: true,
                screen_x: 73.,
                ..Default::default()
            };
            let release = || PageInput::Anchor {
                generation,
                press,
                node,
                input,
                pointer: None,
            };
            let result = state.execute(
                &mut doc,
                InputId {
                    page_key,
                    sequence: sequence + 1,
                },
                release(),
            );
            assert_eq!(result.outcome.errors, 0);
            if button == 0 {
                assert_eq!(doc.document.title, "clicked");
                assert!(
                    matches!(result.effect,Some(Effect::Anchor{href,download:None,..}) if href=="/after")
                );
            } else {
                assert_eq!(doc.document.title, "cancelled");
                assert!(result.outcome.prevented);
                assert!(result.effect.is_none());
            }
            assert!(state
                .execute(
                    &mut doc,
                    InputId {
                        page_key,
                        sequence: sequence + 2
                    },
                    release()
                )
                .effect
                .is_none());
        }
    }

    #[test]
    fn native_page_svg_link_release_dispatches_a_click_and_follows_the_live_address() {
        for (attribute, prevent, expected) in [
            ("href='/before'", false, Some("/before")),
            ("xlink:href='/before'", false, Some("/before")),
            ("xlink:href='/before'", true, None),
        ] {
            let html = format!("<!doctype html><svg><a {attribute} id='link'><rect id='shape' width='9' height='9'/></a></svg>");
            let document = crate::html::parse_loaded_document_with_scripting(&html, true, &|| Ok(())).unwrap();
            let mut doc = PageDocument::new(document);
            let node = (0..doc.document.nodes.len()).find(|&n| doc.document.attr(n, "id") == Some("link")).unwrap();
            let source = format!("document.getElementById('link').addEventListener('click',function(e){{if(!e.isTrusted)throw 'untrusted';document.title='clicked';if({prevent})e.preventDefault();}});");
            let script = crate::loader::Script { node: 0, label: "Click listener".into(), source: source.into() };
            assert_eq!(doc.turn().start_before_load(crate::scripting::Page::new(), &[script], &crate::csp::PolicySet::default()).errors, 0);
            let page_key = owner();
            let press = InputId { page_key, sequence: 1 };
            let mut state = InputState::default();
            let generation = doc.scripting.as_ref().unwrap().dom_commit_generation();
            state.execute(&mut doc, press, PageInput::Press { generation, target: Target::Link(node), rect: None, x: 2, y: 2, shift: false, button: 0, pointer: None });
            let result = state.execute(&mut doc, InputId { page_key, sequence: 2 }, PageInput::Anchor { generation, press, node, input: AnchorMouseInput::default(), pointer: None });
            assert_eq!((result.outcome.errors, doc.document.title.as_str()), (0, "clicked"), "{attribute}");
            let followed = match &result.effect { Some(Effect::Anchor { href, .. }) => Some(href.as_str()), _ => None };
            assert_eq!(followed, expected, "{attribute}");
        }
    }

    #[test]
    fn native_page_form_uses_real_validation_cancelable_submit_and_confirmed_post_request() {
        let html="<!doctype html><form method='post' action='/send'><input required id='field' name='q'><button id='go' name='go' value='yes'>Go</button></form>";
        let document =
            crate::html::parse_loaded_document_with_scripting(html, true, &|| Ok(())).unwrap();
        let mut doc = PageDocument::new(document);
        let node = |id| {
            (0..doc.document.nodes.len())
                .find(|&n| doc.document.attr(n, "id") == Some(id))
                .unwrap()
        };
        let (field, go) = (node("field"), node("go"));
        let script=crate::loader::Script{node:0,label:"Submit listener".into(),source:
            r#"
var calls=0, form=document.querySelector('form');
form.addEventListener('submit', function(e) {
    if (!e.isTrusted || e.submitter !== document.getElementById('go')) throw 'submit event';
    calls++;
    if (calls === 1) e.preventDefault();
});
form.onformdata = function(e) {
    if (calls !== 2 || !e.isTrusted || e.formData.get('q') !== 'value') throw 'entry list';
    e.formData.set('q', 'listener');
    queueMicrotask(function() { e.formData.append('extra', 'worker'); });
    form.setAttribute('action', '/updated?token=keep');
};
"#.into()};
        assert_eq!(
            doc.turn()
                .start_before_load(
                    crate::scripting::Page::new(),
                    &[script],
                    &crate::csp::PolicySet::default()
                )
                .errors,
            0
        );
        let page_key = owner();
        let location = crate::navigation::address(
            "https://example.test/start",
            &crate::navigation::Location::home(),
        )
        .unwrap();
        let context = || {
            Box::new(FormContext {
                current: location.clone(),
                base: location.clone(),
                policy: crate::csp::PolicySet::default(),
                home_search: false,
                generation: None,
                visible: None,
            })
        };
        let mut state = InputState::default();
        for sequence in 1..=3 {
            if sequence == 2 {
                doc.forms.controls.get_mut(&field).unwrap().insert("value");
            }
            doc.document.native_focus.set(Some(go));
            let input = KeyboardInput {
                down: true,
                key: "Enter".into(),
                key_code: 0x0d,
                ..Default::default()
            };
            let result = state.execute(
                &mut doc,
                InputId { page_key, sequence },
                PageInput::Key(input, None, Some(context())),
            );
            assert_eq!(result.outcome.errors, 0);
            match (sequence, result.effect) {
                (1, Some(Effect::Validation(Some(_)))) => {
                    assert_eq!(doc.document.native_focus.get(), Some(field))
                }
                (2, Some(Effect::Validation(None))) => {}
                (3, Some(Effect::Submit(form))) => {
                    assert_eq!(
                        form.submission.location.display(),
                        "https://example.test/updated?token=keep"
                    );
                    assert!(
                        matches!(form.submission.request,crate::http::Request::FormPost{body,..} if body==b"q=listener&go=yes&extra=worker")
                    );
                    assert!(form.candidate.is_none());
                }
                (i, effect) => panic!("Unexpected submission outcome for attempt {i}: {effect:?}"),
            }
        }
    }

    #[test]
    fn native_sandbox_form_post_origin_is_opaque_without_allow_same_origin() {
        let location = crate::navigation::address(
            "https://example.test/start", &crate::navigation::Location::home(),
        ).unwrap();
        for (headers, opaque) in [
            (&["sandbox allow-forms; form-action 'self'"][..], true),
            (&["sandbox allow-forms allow-same-origin; form-action 'self'"][..], false),
            (&["form-action 'self'"][..], false),
            (&["sandbox allow-forms allow-same-origin", "sandbox allow-forms"][..], true),
        ] {
            let document = crate::html::parse_loaded_document_with_scripting(
                "<form method='post' action='/send'><button id=go>Send</button></form>",
                false, &|| Ok(())
            ).unwrap();
            let mut doc = PageDocument::new(document);
            let go = (0..doc.document.nodes.len())
                .find(|&node| doc.document.attr(node, "id") == Some("go")).unwrap();
            doc.document.native_focus.set(Some(go));
            let mut policy = crate::csp::PolicySet::new(&location);
            for header in headers { policy.add_header(header); }
            let result = InputState::default().execute(
                &mut doc, InputId { page_key: owner(), sequence: 1 },
                PageInput::Key(KeyboardInput {
                    down: true, key: "Enter".into(), key_code: 0x0d,
                    ..Default::default()
                }, None, Some(Box::new(FormContext {
                    current: location.clone(), base: location.clone(), policy,
                    home_search: false, generation: None, visible: None,
                }))),
            );
            let Some(Effect::Submit(form)) = result.effect else {
                panic!("Expected a form POST: {headers:?}");
            };
            let crate::http::Request::FormPost { origin, .. } = form.submission.request else {
                panic!("Expected a form POST: {headers:?}");
            };
            assert_eq!(origin.is_none(), opaque, "{headers:?}");
        }
    }

    #[test]
    fn native_form_submit_respects_csp_sandbox_allow_forms_and_form_action() {
        let location = crate::navigation::address(
            "https://example.test/start",
            &crate::navigation::Location::home(),
        ).unwrap();
        let page_key = owner();
        for (header, allowed) in [
            ("sandbox; form-action 'self'", false),
            ("sandbox allow-forms; form-action 'self'", true),
            ("sandbox allow-forms; form-action 'none'", false),
            ("sandbox allow-forms, sandbox", false),
        ] {
            let document = crate::html::parse_loaded_document_with_scripting(
                "<form action='/send'><button id=go>Send</button></form>",
                false, &|| Ok(())
            ).unwrap();
            let mut doc = PageDocument::new(document);
            let go = (0..doc.document.nodes.len())
                .find(|&node| doc.document.attr(node, "id") == Some("go")).unwrap();
            doc.document.native_focus.set(Some(go));
            let mut policy = crate::csp::PolicySet::new(&location);
            policy.add_header(header);
            let result = InputState::default().execute(
                &mut doc,
                InputId { page_key, sequence: 1 },
                PageInput::Key(KeyboardInput {
                    down: true, key: "Enter".into(), key_code: 0x0d,
                    ..Default::default()
                }, None, Some(Box::new(FormContext {
                    current: location.clone(), base: location.clone(), policy,
                    home_search: false, generation: None, visible: None,
                }))),
            );
            assert_eq!(result.outcome.errors, 0, "{header}");
            if allowed {
                assert!(matches!(result.effect, Some(Effect::Submit(_))), "{header}");
            } else {
                assert!(matches!(result.effect, Some(Effect::Message(ref message))
                    if message.contains("sandbox") || message.contains("form-action")),
                    "{header}");
            }
        }
    }

    #[test]
    fn native_page_form_without_scripting_builds_multipart_post_after_validation() {
        let html = "<form method='post' action='/send?keep=yes' enctype='multipart/form-data'>\
                    <input required name='q'><button name='go' value='yes'>Go</button></form>";
        let document =
            crate::html::parse_loaded_document_with_scripting(html, false, &|| Ok(())).unwrap();
        let mut doc = PageDocument::new(document);
        let field = (0..doc.document.nodes.len())
            .find(|&node| doc.document.attr(node, "name") == Some("q")).unwrap();
        let go = (0..doc.document.nodes.len())
            .find(|&node| doc.document.attr(node, "name") == Some("go")).unwrap();
        let page_key = owner();
        let location = crate::navigation::address(
            "https://example.test/start",
            &crate::navigation::Location::home(),
        ).unwrap();
        let mut state = InputState::default();
        let mut send = |doc: &mut PageDocument, sequence| {
            doc.document.native_focus.set(Some(go));
            let input = KeyboardInput {
                down: true,
                key: "Enter".into(),
                key_code: 0x0d,
                ..Default::default()
            };
            state.execute(
                doc,
                InputId { page_key, sequence },
                PageInput::Key(input, None, Some(Box::new(FormContext {
                    current: location.clone(),
                    base: location.clone(),
                    policy: crate::csp::PolicySet::default(),
                    home_search: false,
                    generation: None,
                    visible: None,
                }))),
            ).effect
        };
        assert!(matches!(send(&mut doc, 1), Some(Effect::Validation(Some(_)))));
        doc.forms.controls.get_mut(&field).unwrap().insert("value");
        let Some(Effect::Submit(form)) = send(&mut doc, 2) else { panic!("Expected a multipart submission") };
        assert_eq!(form.submission.location.display(), "https://example.test/send?keep=yes");
        assert!(form.candidate.is_none());
        let crate::http::Request::FormPost {
            body, origin: request_origin, encoding: crate::http::FormPostEncoding::Multipart(boundary),
        } = form.submission.request else { panic!("Expected a typed multipart POST") };
        assert_eq!(request_origin, location.url);
        let boundary = boundary.as_str();
        let expected = format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"q\"\r\n\r\nvalue\r\n\
             --{boundary}\r\nContent-Disposition: form-data; name=\"go\"\r\n\r\nyes\r\n--{boundary}--\r\n"
        );
        assert_eq!(body, expected.as_bytes());
    }

    #[test]
    fn native_page_select_keeps_disabled_rows_and_checks_option_identity_before_change() {
        let html="<!doctype html><select id='picker'><option value='one'>One</option><optgroup label='More'><option disabled>Closed</option><option value='two'>Two</option></optgroup></select>";
        let document =
            crate::html::parse_loaded_document_with_scripting(html, true, &|| Ok(())).unwrap();
        let mut doc = PageDocument::new(document);
        let node = *doc.forms.controls.keys().next().unwrap();
        let script=crate::loader::Script{node:0,label:"Select listener".into(),source:
            "var picker=document.getElementById('picker');var calls='';picker.addEventListener('input',function(){calls+='input,';});picker.addEventListener('change',function(){document.title=calls+picker.value;});".into()};
        assert_eq!(
            doc.turn()
                .start_before_load(
                    crate::scripting::Page::new(),
                    &[script],
                    &crate::csp::PolicySet::default()
                )
                .errors,
            0
        );
        doc.document.native_focus.set(Some(node));
        let page_key = owner();
        let id = |sequence| InputId { page_key, sequence };
        let mut state = InputState::default();
        let enter = KeyboardInput {
            down: true,
            key: "Enter".into(),
            key_code: 0x0d,
            ..Default::default()
        };
        assert!(
            matches!(state.execute(&mut doc,id(1),PageInput::Key(enter,None,None)).effect,Some(Effect::OpenPicker(n)) if n==node)
        );
        let select = doc.forms.controls[&node].select.as_ref().unwrap();
        let generation = doc.scripting.as_ref().unwrap().dom_commit_generation();
        let bounds = super::super::SelectPopupBox {
            x: 0,
            y: 0,
            width: 100,
            height: 80,
            row_height: 20,
            visible: 4,
            scale: 1,
        };
        let model = Picker::capture(node, select, bounds, generation);
        let option = select.options[2].node;
        assert_eq!(model.rows.get(1), Some(&None));
        assert_eq!(model.rows.get(2), Some(&None));
        state.execute(
            &mut doc,
            id(2),
            PageInput::Choose {
                node,
                index: 2,
                option: option + 1,
                generation,
            },
        );
        assert_eq!(
            doc.forms.controls[&node].select.as_ref().unwrap().selected,
            Some(0)
        );
        let result = state.execute(
            &mut doc,
            id(3),
            PageInput::Choose {
                node,
                index: 2,
                option,
                generation,
            },
        );
        assert_eq!(result.outcome.errors, 0);
        assert_eq!(doc.document.title, "input,two");
    }

    #[test]
    fn native_disclosure_release_follows_the_same_node_and_refuses_a_stale_generation() {
        let html = "<!doctype html><details id=d><summary id=s>Summary</summary>Extra</details>";
        let document = crate::html::parse_loaded_document_with_scripting(html, true, &|| Ok(())).unwrap();
        let mut doc = PageDocument::new(document);
        let details = (0..doc.document.nodes.len()).find(|&node| doc.document.is_details(node)).unwrap();
        let summary = (0..doc.document.nodes.len()).find(|&node| doc.document.is_summary(node)).unwrap();
        let script = crate::loader::Script {
            node: 0, label: "Same node changed generation".into(), source: r#"
                var s=document.getElementById('s');
                s.addEventListener('keydown',function() {s.setAttribute('data-changed',s.hasAttribute('data-changed')?'again':'yes');});
            "#.into(),
        };
        assert_eq!(doc.turn().start_before_load(
            crate::scripting::Page::new(), &[script], &crate::csp::PolicySet::default(),
        ).errors, 0);
        let page_key = owner();
        let id = |sequence| InputId { page_key, sequence };
        let mut state = InputState::default();
        let mouse = Pointer { node: Some(summary), moved: false,
            mouse: NativeMouseEvent { input: AnchorMouseInput::default(), detail: 1 } };
        let press = |generation| PageInput::Press {
            generation, target: Target::Content(summary), rect: None, x: 0, y: 0, shift: false, button: 0,
            pointer: Some(mouse),
        };
        let release = |generation, sequence| PageInput::Release {
            generation, press: id(sequence), target: Target::Content(summary), form: None, image_point: None,
            pointer: Some(mouse),
        };
        let generation = doc.scripting.as_ref().unwrap().dom_commit_generation();
        state.execute(&mut doc, id(1), press(generation));
        let result = state.execute(&mut doc, id(2), PageInput::Key(KeyboardInput {
            down: true, key: "x".into(), code: "KeyX".into(), key_code: 0x58, ..Default::default()
        }, None, None));
        assert_eq!(result.outcome.errors, 0);
        assert_eq!(doc.document.attr(summary, "data-changed"), Some("yes"));
        let changed = doc.scripting.as_ref().unwrap().dom_commit_generation();
        assert_ne!(generation, changed);
        state.execute(&mut doc, id(3), release(generation, 1));
        assert!(doc.document.is_closed_details(details));

        // A changed attribute does not end the gesture.
        state.execute(&mut doc, id(4), press(changed));
        state.execute(&mut doc, id(5), PageInput::Key(KeyboardInput {
            down: true, key: "x".into(), code: "KeyX".into(), key_code: 0x58, ..Default::default()
        }, None, None));
        let changed = doc.scripting.as_ref().unwrap().dom_commit_generation();
        let result = state.execute(&mut doc, id(6), release(changed, 4));
        assert_eq!(result.outcome.errors, 0);
        assert!(!doc.document.is_closed_details(details));
    }

    #[test]
    fn keys_and_clicks_work_on_words_of_the_focused_field() {
        for (kind, words) in [("text", true), ("password", false)] {
            let mut doc = PageDocument::new(crate::html::parse(&format!("<input type={kind} value='one two'>")));
            let node = *doc.forms.controls.keys().next().unwrap();
            doc.document.native_focus.set(Some(node));
            let page_key = owner();
            let mut state = InputState::default();
            let mut key = |doc: &mut PageDocument, sequence, code| state.execute(doc, InputId { page_key, sequence },
                PageInput::Key(KeyboardInput { down: true, ctrl: true, key_code: code, ..Default::default() }, None, None));
            key(&mut doc, 1, 0x25);
            assert_eq!(doc.forms.controls[&node].value.cursor, if words { 4 } else { 0 }, "{kind}");
            key(&mut doc, 2, 0x27);
            assert_eq!(doc.forms.controls[&node].value.cursor, 7, "{kind}");
            key(&mut doc, 3, 0x08);
            assert_eq!(doc.forms.controls[&node].value.text(), if words { "one " } else { "" }, "{kind}");
        }
    }

    #[test]
    fn arrow_keys_follow_the_direction_of_the_focused_field() {
        let mut doc = PageDocument::new(crate::html::parse("<input value='\u{5d1}\u{5d2}\u{5d3}'>"));
        let node = *doc.forms.controls.keys().next().unwrap();
        doc.document.native_focus.set(Some(node));
        let page_key = owner();
        let mut state = InputState::default();
        // The cursor is at the end, which is on the left side.
        for (sequence, code, line, cursor) in [(1, 0x27, Some(true), 2), (2, 0x25, Some(true), 3), (3, 0x25, Some(true), 3), (4, 0x27, None, 2)] {
            let order = TabOrder { generation: None, order: FocusOrder::default(), active_summary: None, line };
            state.execute(&mut doc, InputId { page_key, sequence }, PageInput::Key(KeyboardInput {
                down: true, key_code: code, ..Default::default()
            }, Some(order), None));
            assert_eq!(doc.forms.controls[&node].value.cursor, cursor, "{sequence}");
        }
    }

    #[test]
    fn native_disclosure_summary_input_obeys_click_and_keyboard_cancellation() {
        use std::time::{Duration, Instant};
        let mut session = Session::adopt(Box::new(App::new()), Limits::default())
            .map_err(|(_, error)| error).unwrap();
        let window = session.window_ids().next().unwrap();
        session.with_active(window, |app| {
            app.resize(440, 260);
            let html = "<!doctype html><title>ready</title><details id=d><summary id=s>Click summary</summary><p id=extra>Revealed content</p><summary id=second>Ordinary content</summary></details>";
            let mut loaded = crate::loader::local_with_scripts(&crate::navigation::Location::home(), true).unwrap();
            loaded.location = crate::navigation::address("https://example.test/disclosure", &crate::navigation::Location::home()).unwrap();
            loaded.base = loaded.location.clone();
            loaded.document = crate::html::parse_loaded_document_with_scripting(html, true, &|| Ok(())).unwrap();
            loaded.raw = html.into();
            loaded.initial_viewport = None;
            loaded.scripts = vec![crate::loader::Script {
                node: 0, label: "Disclosure input".into(), source: r#"
                    var s=document.getElementById('s'), d=document.getElementById('d'), clicks=0;
                    s.addEventListener('click',function(event){
                        clicks++;
                        if (!(event instanceof MouseEvent) || !event.isTrusted ||
                            event.button!==0 || event.buttons!==0) {
                            document.title='wrong native mouse event'; return;
                        }
                        if (clicks<=2 && (event.detail!==1 || event.screenX!==81 ||
                            event.screenY!==109 || !event.shiftKey || event.clientX<=0)) {
                            document.title='wrong pointer data'; return;
                        }
                        if (clicks===3 && (event.detail!==0 || event.screenX!==0 || event.clientX!==0)) {
                            document.title='wrong keyboard data'; return;
                        }
                        document.title='click '+clicks+' '+d.open;
                        if(clicks===1) event.preventDefault();
                    });
                    s.addEventListener('keydown',function(event){
                        if(event.key==='Enter') {event.preventDefault();document.title='enter canceled';}
                    });
                "#.into(),
            }];
            assert!(app.finish_navigation(crate::app::NavigationKind::New, loaded, false));
            let drive = |app: &mut App, title: &str| {
                let deadline = Instant::now() + Duration::from_secs(20);
                while app.native_page_frame().is_none_or(|frame| frame.title != title) {
                    assert!(Instant::now() < deadline, "Waiting for {title}: {}", app.status);
                    if !app.poll_native_page() { std::thread::sleep(Duration::from_millis(1)); }
                }
            };
            let visible = |app: &App| app.native_page_frame().unwrap().viewport.runs.iter()
                .any(|run| run.text.contains("Revealed"));
            drive(app, "ready");
            assert!(!visible(app));
            let summary = app.native_page_frame().unwrap().viewport.rendered_summaries[0];
            app.key_event(KeyboardInput {
                down: true, key: "Tab".into(), code: "Tab".into(), key_code: 0x09, ..Default::default()
            });
            let deadline = Instant::now() + Duration::from_secs(20);
            while app.native_page_frame().is_none_or(|frame| frame.native_focus != Some(summary)) {
                assert!(Instant::now() < deadline, "Waiting for summary focus: {}", app.status);
                if !app.poll_native_page() { std::thread::sleep(Duration::from_millis(1)); }
            }
            for (title, shown) in [("click 1 false", false), ("click 2 false", true)] {
                let frame = app.native_page_frame().unwrap();
                assert_eq!(frame.viewport.rendered_summaries.len(), 1);
                let node = frame.viewport.rendered_summaries[0];
                let bounds = frame.viewport.border_rects[node].unwrap();
                let x = bounds.x + 3;
                let y = app.content_top() + bounds.y + bounds.height / 2 - frame.scroll;
                app.native_input.series = None;
                assert!(app.native_content_press(x, y, false));
                let input = AnchorMouseInput { screen_x: 81.0, screen_y: 109.0, shift: true, ..Default::default() };
                let (_, anchor) = app.release_anchor_pointer(None, x, y, false, input);
                assert!(anchor.is_none());
                drive(app, title);
                assert_eq!(visible(app), shown);
            }
            app.key_event(KeyboardInput {
                down: true, key: "Enter".into(), code: "Enter".into(), key_code: 0x0d, ..Default::default()
            });
            drive(app, "enter canceled");
            assert!(visible(app));
            for down in [true, false] {
                app.key_event(KeyboardInput {
                    down, key: " ".into(), code: "Space".into(), key_code: 0x20, ..Default::default()
                });
            }
            drive(app, "click 3 true");
            assert!(!visible(app));
        }).unwrap();
    }

    #[test]
    fn native_page_busy_actor_preserves_admitted_keys_and_actual_text_fifo() {
        use std::time::{Duration, Instant};
        let mut session = Session::adopt(Box::new(App::new()), Limits::default())
            .map_err(|(_, e)| e)
            .unwrap();
        let window = session.window_ids().next().unwrap();
        session.with_active(window,|app|{
            app.resize(400,230);
            let html="<!doctype html><title>Initial</title><input id='field'>";
            let mut loaded=crate::loader::local_with_scripts(&crate::navigation::Location::home(),true).unwrap();
            loaded.location=crate::navigation::address("https://example.test/keys",&crate::navigation::Location::home()).unwrap();
            loaded.base=loaded.location.clone();
            loaded.document=crate::html::parse_loaded_document_with_scripting(html,true,&||Ok(())).unwrap();
            loaded.raw=html.into();
            loaded.initial_viewport=None;
            loaded.scripts=vec![crate::loader::Script{node:0,label:"Input witness".into(),source:
                "var field=document.getElementById('field');field.addEventListener('input',function(){document.title=field.value;});".into()}];
            assert!(app.finish_navigation(crate::app::NavigationKind::New,loaded,false));
            let drive=|app:&mut App,predicate:&dyn Fn(&App)->bool|{
                let deadline=Instant::now()+Duration::from_secs(20);
                while !predicate(app){
                    assert!(Instant::now()<deadline,"Native page input delivery stalled: {}",app.status);
                    if !app.poll_native_page(){std::thread::sleep(Duration::from_millis(1));}
                }
            };
            drive(app,&|a|a.native_page_frame().is_some_and(|f|f.title=="Initial"));
            let frame=app.native_page_frame().unwrap();
            let field=frame.viewport.controls.first().unwrap();
            let x=field.x+field.width/2;
            let y=app.content_top()+field.y+field.height/2-frame.scroll;
            assert!(app.native_content_press(x,y,false));
            assert!(app.native_content_release(x,y,None,false));
            let expected="abcdefghijklmnopqrst";
            for ch in expected.chars(){
                let key=KeyboardInput{down:true,key:ch.to_string(),key_code:ch.to_ascii_uppercase() as u32,..Default::default()};
                let (_,cancel)=app.key_event(key);
                assert!(!cancel);
                let ticket=app.take_native_translation().expect("Expected an accepted keyboard translation").key;
                app.native_key_unit(ticket,ch as u16);
            }
            assert!(app.native_input_pending(),"The fixture must exercise worker backpressure");
            drive(app,&|a|a.native_page_frame().is_some_and(|f|f.title==expected));
        }).unwrap();
    }

    #[test]
    fn a_press_and_a_drag_find_letters_with_the_font_of_the_page() {
        use std::time::{Duration, Instant};
        let html = "<!doctype html><title>ready</title><input value='iiiiiiiiWWWW' style='width:320px'><textarea style='width:320px'>iiiiiiiiWWWW</textarea>";
        let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, error)| error).unwrap();
        let window = session.window_ids().next().unwrap();
        session.with_active(window, |app| {
            app.base_fonts = crate::fonts::Book::system();
            app.fonts = app.base_fonts.clone();
            app.resize(500, 400);
            let mut loaded = crate::loader::local_with_scripts(&crate::navigation::Location::home(), true).unwrap();
            loaded.location = crate::navigation::address("https://example.test/letters", &crate::navigation::Location::home()).unwrap();
            loaded.base = loaded.location.clone();
            loaded.document = crate::html::parse_loaded_document_with_scripting(html, true, &|| Ok(())).unwrap();
            loaded.raw = html.into();
            loaded.initial_viewport = None;
            assert!(app.finish_navigation(crate::app::NavigationKind::New, loaded, false));
            let drive = |app: &mut App, predicate: &dyn Fn(&App) -> bool| {
                let deadline = Instant::now() + Duration::from_secs(20);
                while !predicate(app) {
                    assert!(Instant::now() < deadline, "Waiting for the page: {} {}", app.status, app.title());
                    if !app.poll_native_page() { std::thread::sleep(Duration::from_millis(1)); }
                }
            };
            for index in [0, 1] {
                drive(app, &|app| !app.native_input_pending() && app.native_input_frame().is_some_and(|frame| frame.dom_generation.is_some()));
                app.end_series();
                let frame = app.native_input_frame().unwrap();
                let rect = &frame.viewport.controls[index];
                let line = rect.text_font.as_ref().expect("the field has a font").line("iiiiiiiiWWWW", Some(false));
                let (node, wide, narrow) = (rect.node, rect.x + 6 + line.x(8), rect.x + 6 + line.x(2));
                assert_ne!((wide - rect.x - 6) / (crate::app::GLYPH_ADVANCE * rect.scale), 8, "letters of one width would do too");
                let y = rect.y + 4 + line.height() / 2 - frame.scroll + app.content_top();
                let place = move |app: &mut App| app.test_page_read(move |_, forms, _| {
                    let value = &forms.controls[&node].value;
                    (value.anchor, value.cursor)
                });
                app.pointer_down(wide, y, false);
                assert_eq!(place(app), (8, 8), "press in field {index}");
                app.pointer_move(narrow, y, true);
                assert_eq!(place(app), (8, 2), "drag in field {index}");
                app.pointer_up(narrow, y);
            }
        }).unwrap();
    }

    #[test]
    fn a_press_takes_the_control_from_the_last_frame_and_its_place_from_the_window() {
        let page_key = super::tests::owner();
        let (document, forms) = { let doc = crate::html::parse("<input value=red>"); let forms = crate::forms::Forms::new(&doc); (doc, forms) };
        let node = *forms.controls.keys().next().unwrap();
        let place = |node| FieldPlace { node, x: 1, y: 2, width: 30, height: 4, scale: 3 };
        let request = |node| Request {
            id: InputId { page_key, sequence: 1 }, view: None, pending_control: None, background: None,
            action: PageInput::Press { generation: None, target: Target::Control(node), rect: Some(place(node)), x: 0, y: 0, shift: false, button: 0, pointer: None },
        };
        let view = |document: &crate::html::Document| HitView {
            revision: 1, generation: None, paint_refused: false, scroll: 0, scroll_x: 0,
            layout: Some(crate::layout::layout(document, 300).into_parts().0.into()),
        };
        let mut state = InputState::default();
        state.look(&request(node), &view(&document));
        let shown = state.field.clone().expect("the frame shows the field");
        assert_ne!((shown.width, shown.scale), (30, 3));
        let rect = place(node).on(state.field.as_ref()).unwrap();
        assert_eq!((rect.node, rect.x, rect.y, rect.width, rect.height, rect.scale, rect.color), (node, 1, 2, 30, 4, 3, shown.color));
        let seen = ControlPlace { node, x: rect.x, y: rect.y, width: rect.width, height: rect.height, scale: rect.scale, rtl: rect.rtl, image: None };
        assert_eq!(FieldPlace::of(&seen), place(node));
        assert!(place(node + 1).on(state.field.as_ref()).is_none());
        // A frame without the field leaves none of an older frame.
        state.look(&request(node), &view(&crate::html::parse("<p>no field")));
        assert!(state.field.is_none());
    }

    #[test]
    fn a_press_on_a_field_without_a_frame_only_gives_it_the_focus() {
        let page_key = super::tests::owner();
        let mut doc = PageDocument::new(crate::html::parse("<input value=red>"));
        let node = *doc.forms.controls.keys().next().unwrap();
        doc.forms.controls.get_mut(&node).unwrap().value.move_to(2, false);
        let rect = FieldPlace { node, x: 0, y: 0, width: 200, height: 20, scale: 1 };
        let mut state = InputState::default();
        let press = InputId { page_key, sequence: 1 };
        state.execute(&mut doc, press, PageInput::Press { generation: None, target: Target::Control(node), rect: Some(rect), x: 0, y: 0, shift: false, button: 0, pointer: None });
        assert_eq!(doc.document.native_focus.get(), Some(node));
        state.execute(&mut doc, InputId { page_key, sequence: 2 }, PageInput::DragField { generation: None, press, node, rect, x: 190, y: 0 });
        let value = &doc.forms.controls[&node].value;
        assert_eq!((value.anchor, value.cursor), (2, 2));
    }

    #[test]
    fn a_second_click_chooses_words_of_a_page_with_scripts() {
        use std::time::{Duration, Instant};
        let html = "<!doctype html><title>ready</title><p id=text>one two<b>th</b>ree, four</p><p>last</p><input id=field value='red green'>";
        let mut session = Session::adopt(Box::new(App::new()), Limits::default()).map_err(|(_, error)| error).unwrap();
        let window = session.window_ids().next().unwrap();
        session.with_active(window, |app| {
            app.resize(500, 400);
            let mut loaded = crate::loader::local_with_scripts(&crate::navigation::Location::home(), true).unwrap();
            loaded.location = crate::navigation::address("https://example.test/words", &crate::navigation::Location::home()).unwrap();
            loaded.base = loaded.location.clone();
            loaded.document = crate::html::parse_loaded_document_with_scripting(html, true, &|| Ok(())).unwrap();
            loaded.raw = html.into();
            loaded.initial_viewport = None;
            loaded.scripts = vec![crate::loader::Script { node: 0, label: "Words".into(), source: "var f=document.getElementById('field');\
                f.addEventListener('dblclick',function(){document.title=f.selectionStart+'-'+f.selectionEnd;});".into() }];
            assert!(app.finish_navigation(crate::app::NavigationKind::New, loaded, false));
            let drive = |app: &mut App, predicate: &dyn Fn(&App) -> bool| {
                let deadline = Instant::now() + Duration::from_secs(20);
                while !predicate(app) {
                    assert!(Instant::now() < deadline, "Waiting for the page: {} {}", app.status, app.title());
                    if !app.poll_native_page() { std::thread::sleep(Duration::from_millis(1)); }
                }
            };
            drive(app, &|app| app.native_input_frame().is_some_and(|frame| frame.dom_generation.is_some()));
            // A slow machine can end a series, and then it starts again.
            let press = |app: &mut App, x: i32, y: i32, clicks: u8| for _ in 0..50 {
                app.end_series();
                for _ in 0..clicks {
                    app.pointer_down(x, y, false);
                    app.pointer_up(x, y);
                }
                if app.choosing(false) == Some(clicks) { return; }
            };
            for (text, clicks, chosen) in [("th", 2, "twothree"), ("last", 2, "last"), ("th", 3, "one twothree, four")] {
                let frame = app.native_input_frame().unwrap();
                let run = frame.viewport.runs.iter().find(|run| run.text == text).unwrap();
                let ((left, width), y) = (run.part(0, 1), run.y + run.height() / 2 - frame.scroll);
                let y = y + app.content_top();
                press(app, left + width / 2, y, clicks);
                assert_eq!(app.selected_text(), chosen, "{text}");
            }
            let frame = app.native_input_frame().unwrap();
            let rect = frame.viewport.controls[0].clone();
            let y = rect.y + rect.height / 2 - frame.scroll + app.content_top();
            press(app, rect.x + 8, y, 2);
            drive(app, &|app| app.title().contains("0-3"));
        }).unwrap();
    }

    #[test]
    fn background_press_uses_only_a_current_unchanged_noninteractive_hit() {
        use super::super::page_worker::InspectorCommand;
        use std::time::{Duration, Instant};

        let html = "<!doctype html><title>ready</title><input id=field><span id=note></span>\
            <button id=cover style='display:none;position:fixed;left:140px;top:50px;width:150px;height:120px'>Cover</button>";
        let mut session = Session::adopt(Box::new(App::new()), Limits::default())
            .map_err(|(_, error)| error).unwrap();
        let window = session.window_ids().next().unwrap();
        session.with_active(window, |app| {
            app.resize(400, 250);
            let mut loaded = crate::loader::local_with_scripts(&crate::navigation::Location::home(), true).unwrap();
            loaded.location = crate::navigation::address("https://example.test/background-hit",
                &crate::navigation::Location::home()).unwrap();
            loaded.base = loaded.location.clone();
            loaded.document = crate::html::parse_loaded_document_with_scripting(html, true, &|| Ok(())).unwrap();
            loaded.raw = html.into();
            loaded.initial_viewport = None;
            loaded.scripts = vec![crate::loader::Script { node: 0, label: "Background hit witness".into(),
                source: "document.title='ready';".into() }];
            assert!(app.finish_navigation(crate::app::NavigationKind::New, loaded, false));
            let drive = |app: &mut App, predicate: &dyn Fn(&App) -> bool| {
                let deadline = Instant::now() + Duration::from_secs(20);
                while !predicate(app) {
                    assert!(Instant::now() < deadline, "Waiting for the background frame: {}", app.status);
                    if !app.poll_native_page() { std::thread::sleep(Duration::from_millis(1)); }
                }
            };
            drive(app, &|app| app.native_input_frame().is_some_and(|frame| frame.dom_generation.is_some()));
            let x = 220;
            let window_y = app.content_top() + 95;
            let (before, target @ (Target::Background | Target::Content(_)), y) =
                app.displayed_input_target(x, window_y).unwrap() else {
                panic!("The original position must be background.");
            };
            let frame = app.native_input_frame().unwrap();
            let basis = BackgroundHit { revision: frame.revision, scroll: frame.scroll, scroll_x: frame.scroll_x,
                element: frame.viewport.element_node_at(x, y), x, y };
            let page_key = app.native_page_key().unwrap();
            let (left, view) = (ShownView(1), ShownView(2));
            let request = |background| Request {
                id: InputId { page_key, sequence: 1 },
                action: PageInput::Press { generation: before, target,
                    rect: None, x, y, shift: false, button: 0, pointer: None },
                view: Some(view), pending_control: None, background: Some(background),
            };
            let generation = |request: &Request| match request.action {
                PageInput::Press { generation, .. } => generation,
                _ => unreachable!(),
            };
            let evaluate = |app: &mut App, source: &str| {
                assert!(app.try_native_page_command(Command::Inspector(
                    page_key, InspectorCommand::Evaluate(source.into()),
                )).is_ok());
            };
            evaluate(app, "document.getElementById('note').setAttribute('title','unrelated');");
            drive(app, &|app| app.native_input_frame().is_some_and(|frame| frame.dom_generation != before));
            let frame = app.native_input_frame().unwrap();
            let fresh = frame.dom_generation.unwrap();
            let mut unchanged = request(basis);
            unchanged.refresh_background_hit(&HitView::of(frame, Some(frame.viewport.clone())), Some(fresh));
            assert_eq!(generation(&unchanged), Some(fresh));
            let mut superseded = request(BackgroundHit { revision: basis.revision + 1, ..basis });
            superseded.refresh_background_hit(&HitView::of(frame, Some(frame.viewport.clone())), Some(fresh));
            assert_eq!(generation(&superseded), before);
            // The window has left the view of the click since then.
            let mut late = request(basis);
            late.view = Some(left);
            late.refresh_background_hit(&HitView::of(frame, Some(frame.viewport.clone())), Some(fresh));
            assert_eq!((generation(&late), late.view.is_none()), (Some(fresh), true));
            // Nothing is known about a page that is leaving or was not drawn.
            for (current, refused) in [(None, false), (before, false), (Some(fresh), true)] {
                let mut unknown = request(basis);
                let mut view = HitView::of(frame, Some(frame.viewport.clone()));
                view.paint_refused = refused;
                unknown.refresh_background_hit(&view, current);
                assert_eq!((generation(&unknown), unknown.view.is_some()), (before, true));
            }

            evaluate(app, "document.getElementById('cover').style.display='block';");
            drive(app, &|app| app.displayed_input_target(x, window_y)
                .is_some_and(|(_, target, _)| matches!(target, Target::Control(_))));
            let frame = app.native_input_frame().unwrap();
            let mut covered = request(basis);
            covered.refresh_background_hit(&HitView::of(frame, Some(frame.viewport.clone())), frame.dom_generation);
            assert_eq!((generation(&covered), covered.view.is_some()), (before, true));
        }).unwrap();
    }

    #[test]
    fn native_control_press_revalidates_the_requested_frame_before_queued_text() {
        use std::time::{Duration, Instant};

        for superseded in [false, true] {
            let mut session = Session::adopt(Box::new(App::new()), Limits::default())
                .map_err(|(_, error)| error).unwrap();
            let window = session.window_ids().next().unwrap();
            session.with_active(window, |app| {
                app.resize(400, 230);
                let html = "<!doctype html><title>Initial</title><input id='field'>";
                let mut loaded = crate::loader::local_with_scripts(&crate::navigation::Location::home(), true).unwrap();
                loaded.location = crate::navigation::address(
                    "https://example.test/pointer-repaint", &crate::navigation::Location::home(),
                ).unwrap();
                loaded.base = loaded.location.clone();
                loaded.document = crate::html::parse_loaded_document_with_scripting(html, true, &|| Ok(())).unwrap();
                loaded.raw = html.into();
                loaded.initial_viewport = None;
                loaded.scripts = vec![crate::loader::Script {
                    node: 0, label: "Repaint input order".into(), source: r#"
                        var field = document.getElementById('field');
                        var eventOrder = '';
                        field.addEventListener('focus', function () { eventOrder += 'f'; });
                        field.addEventListener('click', function () { eventOrder += 'c'; });
                        field.addEventListener('keydown', function () { eventOrder += 'd'; });
                        field.addEventListener('input', function () {
                            eventOrder += 'i';
                            document.title = eventOrder + ':' + field.value;
                        });
                    "#.into(),
                }];
                assert!(app.finish_navigation(crate::app::NavigationKind::New, loaded, false));
                let drive = |app: &mut App, predicate: &dyn Fn(&App) -> bool| {
                    let deadline = Instant::now() + Duration::from_secs(20);
                    while !predicate(app) {
                        assert!(Instant::now() < deadline, "Waiting for native pointer readiness: {}", app.status);
                        if !app.poll_native_page() { std::thread::sleep(Duration::from_millis(1)); }
                    }
                };
                drive(app, &|app| app.native_input_frame().is_some_and(|frame|
                    frame.title == "Initial" && !frame.viewport.controls.is_empty()));
                let frame = app.native_input_frame().unwrap();
                let rect = frame.viewport.controls.first().unwrap();
                let node = rect.node;
                let x = rect.x + rect.width / 2;
                let y = app.content_top() + rect.y + rect.height / 2 - frame.scroll;

                assert!(app.request_visual_update());
                assert!(app.native_page_frame().is_some() && app.native_input_frame().is_none());
                assert!(app.native_content_press(x, y, false));
                assert!(app.native_content_release(x, y, None, false));
                assert_eq!(
                    app.native_input.pending.iter().filter(|request| request.pending_control.is_some()).count(), 2,
                );
                let (_, cancelled) = app.key_event(KeyboardInput {
                    down: true, key: "a".into(), code: "KeyA".into(), key_code: 0x41, ..Default::default()
                });
                assert!(!cancelled);
                let translation = app.take_native_translation().expect("queued native key translation");
                app.native_key_unit(translation.key, b'a' as u16);

                if superseded {
                    assert!(app.request_visual_update());
                    drive(app, &|app| app.native_input_frame().is_some() && !app.native_input_pending());
                    let frame = app.native_input_frame().unwrap();
                    assert_eq!(frame.title, "Initial");
                    assert!(frame.native_focus.is_none());
                    assert!(app.native_content_press(x, y, false));
                    assert!(app.native_content_release(x, y, None, false));
                    drive(app, &|app| app.native_input_frame().is_some_and(|frame| frame.native_focus == Some(node)));
                } else {
                    drive(app, &|app| app.native_input_frame().is_some_and(|frame|
                        frame.native_focus == Some(node) && frame.title == "fcdi:a"));
                }
            }).unwrap();
        }
    }


    #[test]
    fn native_page_key_default_waits_for_its_own_actual_character_and_obeys_prevent_default() {
        let html = "<!doctype html><title>Before</title><input id='field'>";
        let document =
            crate::html::parse_loaded_document_with_scripting(html, true, &|| Ok(())).unwrap();
        let mut doc = PageDocument::new(document);
        let field = *doc.forms.controls.keys().next().unwrap();
        let script = crate::loader::Script { node: 0, label: "Input listener".into(),
            source: "document.getElementById('field').addEventListener('keydown', function(e){ if(e.key === 'a') e.preventDefault(); });".into() };
        let startup = doc.turn().start_before_load(
            crate::scripting::Page::new(),
            &[script],
            &crate::csp::PolicySet::default(),
        );
        assert_eq!(startup.errors, 0);
        doc.document.native_focus.set(Some(field));
        let page_key = owner();
        let ticket = |sequence| InputId { page_key, sequence };
        let mut state = InputState::default();
        for (sequence, ch) in [(1, 'a'), (2, 'b')] {
            let input = KeyboardInput {
                down: true,
                key: ch.to_string(),
                key_code: ch.to_ascii_uppercase() as u32,
                ..Default::default()
            };
            let result = state.execute(
                &mut doc,
                ticket(sequence),
                PageInput::Key(input, None, None),
            );
            assert_eq!(result.outcome.prevented, ch == 'a');
        }
        assert_eq!(doc.forms.controls[&field].value.text(), "");
        for (sequence, key, ch) in [(3, 1, 'a'), (4, 2, 'b'), (5, 2, 'b')] {
            state.execute(
                &mut doc,
                ticket(sequence),
                PageInput::Text {
                    key: Some(ticket(key)),
                    ch,
                },
            );
        }
        assert_eq!(doc.forms.controls[&field].value.text(), "b");
    }
}

#[cfg(test)]
mod formless_default_tests {
 use super::*;
 fn fixture(markup:&str,disabled:bool,cancel:bool)->(PageDocument,usize){
  let document=crate::html::parse_loaded_document_with_scripting(&format!("<!doctype html><body>{markup}<input id=keep value=seed>"),true,&||Ok(())).unwrap();let mut doc=PageDocument::new(document);let node=(0..doc.document.nodes.len()).find(|&n|doc.document.attr(n,"id")==Some("go")).unwrap();
  let script=crate::loader::Script{node:0,label:"Ownerless native click".into(),source:format!("var clicks=0;document.getElementById('go').onclick=function(e){{if(!e.isTrusted)throw 'native click';clicks++;document.title='Page click '+clicks;{}}};",if cancel{"e.preventDefault();"}else{""})};assert_eq!(doc.turn().start_before_load(crate::scripting::Page::new(),&[script],&crate::csp::PolicySet::default()).errors,0);assert_eq!(doc.forms.controls[&node].disabled,disabled);(doc,node)
 }
 #[test]
 fn formless_button_native_page_submit_image_auto_and_orphan_have_no_effect(){
  for markup in ["<button id=go>Go</button>","<button id=go type=submit>Go</button>","<button id=go form=missing>Go</button>","<input id=go type=submit value=Go>","<input id=go type=image alt=Go>"]{
   let(mut doc,node)=fixture(markup,false,false);assert_eq!(doc.forms.controls[&node].owner,None);let kind=doc.forms.controls[&node].kind;
   for round in 1..=2{let mut effect=None;let out=activate(&mut doc,node,None,Some((7,9)),None,&mut effect);assert!(effect.is_none(),"{markup}: {effect:?}");assert_eq!(out.errors,0);assert!(!out.prevented);assert_eq!(doc.document.title,format!("Page click {round}"));assert_eq!(doc.forms.controls[&node].kind,kind);assert_eq!(doc.forms.controls[&node].owner,None);assert_eq!(doc.scripting.as_ref().unwrap().error_count(),0);}
  }
 }
 #[test]
 fn formless_button_native_page_cancelled_disabled_defaults_do_not_create_effects(){
  for(disabled,cancel)in[(false,true),(true,false)]{let markup=if disabled{"<button id=go disabled>Go</button>"}else{"<button id=go>Go</button>"};let(mut doc,node)=fixture(markup,disabled,cancel);let before=doc.document.title.clone();let mut effect=None;let out=activate(&mut doc,node,None,None,None,&mut effect);assert!(effect.is_none());assert_eq!(out.errors,0);assert_eq!(out.prevented,cancel);assert_eq!(doc.document.title,if disabled{before}else{"Page click 1".into()});assert_eq!(doc.scripting.as_ref().unwrap().error_count(),0);}
 }
}


#[cfg(test)]
mod label_activation_tests {
    use super::*;
    fn find(doc: &PageDocument, id: &str) -> usize {
        (0..doc.document.nodes.len()).find(|&n| doc.document.attr(n,"id")==Some(id)).unwrap()
    }
    #[test]
    fn native_label_click_cancels_before_control_default_and_revalidates_relationship() {
        let document=crate::html::parse_loaded_document_with_scripting(
            "<!doctype html><label id=l for=c>Toggle</label><input id=c type=checkbox><input id=other type=checkbox>",true,&||Ok(())).unwrap();
        let mut doc=PageDocument::new(document);
        let (label,control)=(find(&doc,"l"),find(&doc,"c"));
        let script=crate::loader::Script{node:0,label:"Original native label".into(),source:r#"
            var calls='',round=0,l=document.getElementById('l'),c=document.getElementById('c');
            l.onclick=function(e){if(!e.isTrusted||e.target!==l)throw 'source target';calls+='L';if(round++===0)e.preventDefault();};
            c.onclick=function(e){if(!e.isTrusted||e.target!==c)throw 'control target';calls+='C';};
            c.oninput=function(){calls+='I';};c.onchange=function(){calls+='H';};
        "#.into()};
        assert_eq!(doc.turn().start_before_load(crate::scripting::Page::new(),&[script],&crate::csp::PolicySet::default()).errors,0);
        let page_key=super::tests::owner();let mut state=InputState::default();
        let target=Target::Label{node:label,control};
        for sequence in [1,3] {
            let generation=doc.scripting.as_ref().unwrap().dom_commit_generation();
            let id=InputId{page_key,sequence};
            state.execute(&mut doc,id,PageInput::Press{generation,target,rect:None,x:0,y:0,shift:false,button:0,pointer:None});
            let result=state.execute(&mut doc,InputId{page_key,sequence:sequence+1},PageInput::Release{generation,press:id,target,form:None,image_point:None,pointer:None});
            assert_eq!(result.outcome.errors,0,"{}",doc.scripting.as_ref().unwrap().report());
            assert_eq!(result.outcome.prevented,sequence==1);
            assert_eq!(doc.forms.controls[&control].checked,sequence==3);
            assert_eq!(doc.forms.controls[&control].dirty_checked,sequence==3);
            assert_ne!(doc.document.native_focus.get(),Some(control),"No painted box supplied");
        }
        let result=doc.scripting.as_mut().unwrap().console_eval(&mut doc.document,&mut doc.forms,
            "if(calls!=='LLCIH')throw 'exact source/default order';l.onclick=function(){l.htmlFor='other';};");
        assert_eq!(result.errors,0);
        let generation=doc.scripting.as_ref().unwrap().dom_commit_generation();let id=InputId{page_key,sequence:5};
        state.execute(&mut doc,id,PageInput::Press{generation,target,rect:None,x:0,y:0,shift:false,button:0,pointer:None});
        let result=state.execute(&mut doc,InputId{page_key,sequence:6},PageInput::Release{generation,press:id,target,form:None,image_point:None,pointer:None});
        assert_eq!(result.outcome.errors,0);
        assert!(doc.forms.controls[&control].checked,"Changed association must not forward old control");
        assert!(!doc.forms.controls[&find(&doc,"other")].checked,"Changed association must not retarget gesture");
    }
    #[test]
    fn label_source_rejects_interactive_descendants_detachment_and_foreign_labels() {
        let document=crate::html::parse("<label id=l for=c><span id=s>Text</span><a id=a href=#x>Link</a><button id=b>Button</button></label><input id=c><svg><label id=foreign for=c>Foreign</label></svg>");
        let mut doc=PageDocument::new(document);let control=find(&doc,"c");let label=find(&doc,"l");let span=find(&doc,"s");
        assert_eq!(label_source(&doc.document,span,control),Some(label));
        for id in ["a","b","foreign","c"] { assert_eq!(label_source(&doc.document,find(&doc,id),control),None); }
        doc.document.nodes[label].children.retain(|&n|n!=span);
        assert_eq!(label_source(&doc.document,span,control),None);
    }
}
