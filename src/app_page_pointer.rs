//! Mouse events of page content: which element a press and a release meet,
//! the events they send, and the defaults that a script can stop.
use super::super::page_presentation::shown_page::texts;
use super::*;
use std::time::{Duration, Instant};

/// Presses closer in time and place than this count as one series of clicks.
const SERIES_TIME: Duration = Duration::from_millis(500);
const SERIES_REACH: u32 = 4;

/// A page position that no content reaches.
pub(super) const OUTSIDE: (i32, i32) = (i32::MIN / 4, i32::MIN / 4);

/// Where the mouse was on the displayed page, and what it carried.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Pointer {
    /// The innermost element at the point. None means the empty canvas.
    pub(super) node: Option<usize>,
    pub(super) mouse: NativeMouseEvent,
    /// The mouse left the place of the press before the release.
    pub(super) moved: bool,
}

crate::wire::wire!(struct Pointer { node, mouse, moved });

/// The press that waits for its release on the page side.
#[derive(Clone, Copy)]
pub(super) struct Pressed {
    id: InputId,
    node: usize,
    pub(super) prevented: bool,
}

/// The series of presses that `detail` counts.
#[derive(Clone, Copy)]
pub(super) struct Series {
    at: Instant,
    x: i32,
    y: i32,
    button: u8,
    count: u8,
}

fn is_element(document: &crate::html::Document, node: usize) -> bool {
    document.nodes.get(node).is_some_and(|entry| matches!(entry.kind, crate::html::NodeKind::Element { .. }))
}

/// The element that receives the mouse events of a hit. An inert part of the
/// page does not take part in hits, so what holds it receives them.
fn receiver(document: &crate::html::Document, hit: Option<usize>) -> Option<usize> {
    let root = || document.nodes.first()?.children.iter().copied().find(|&node| is_element(document, node));
    let hit = hit.or_else(root)?;
    if !document.nodes.connected(hit) { return None; }
    let mut target = Some(hit);
    for node in document.nodes.ancestors(hit) {
        if document.attr(node, "inert").is_some() { target = document.nodes.parent(node); }
    }
    target.filter(|&node| is_element(document, node))
}

/// The element that a press activates. A disabled control takes no part, and
/// what holds it does.
fn activated(doc: &PageDocument, hit: usize) -> Option<usize> {
    let mut target = Some(hit);
    for node in doc.document.nodes.ancestors(hit) {
        if doc.forms.controls.get(&node).is_some_and(|control| control.disabled) { target = doc.document.nodes.parent(node); }
    }
    target
}

/// A click belongs to the innermost element that holds the press and the
/// release.
fn click_target(document: &crate::html::Document, press: usize, release: usize) -> Option<usize> {
    let nodes = &document.nodes;
    if !nodes.connected(press) || !nodes.connected(release) { return None; }
    let (mut a, mut b) = (press, release);
    let (mut above, mut below) = (nodes.ancestors(a).count(), nodes.ancestors(b).count());
    while a != b {
        if above >= below { a = nodes.parent(a)?; above -= 1; } else { b = nodes.parent(b)?; below -= 1; }
    }
    is_element(document, a).then_some(a)
}

fn leaving(doc: &PageDocument) -> bool {
    doc.scripting.as_ref().is_some_and(|page| page.has_navigation_request())
}

fn send(doc: &mut PageDocument, node: usize, name: &str, mouse: NativeMouseEvent) -> Outcome {
    doc.scripting.as_mut().map_or_else(Outcome::default, |page| {
        page.mouse_event(&mut doc.document, &mut doc.forms, node, name, mouse)
    })
}

/// The control that a hit works on, directly or through its content or label.
fn control_of(target: Target) -> Option<usize> {
    match target {
        Target::Control(control) | Target::Label { control, .. } => Some(control),
        _ => None,
    }
}

impl InputState {
    /// Sends `mousedown`. None means that the press ends here.
    pub(super) fn mouse_down(
        &mut self, doc: &mut PageDocument, id: InputId, target: &mut Target,
        pointer: Option<Pointer>, out: &mut Outcome,
    ) -> Option<bool> {
        self.pressed = None;
        let Some(pointer) = pointer else { return Some(false); };
        doc.document.user_action.note_pointing(true);
        if pointer.mouse.input.button == 0 {
            let node = receiver(&doc.document, pointer.node).and_then(|node| activated(doc, node));
            doc.press(node, By::Pointer);
        }
        if let Target::Control(node) = *target {
            // A disabled control takes no part in the mouse.
            if doc.forms.controls.get(&node).is_some_and(|control| control.disabled) { return None; }
        }
        let owner = match *target {
            Target::Control(node) | Target::Link(node) => Some(node),
            Target::Label { node, .. } | Target::Content(node) => Some(node),
            Target::Background => None,
        };
        if owner.is_some_and(|node| crate::focusable::is_inert(&doc.document, node)) { *target = Target::Background; }
        let node = receiver(&doc.document, pointer.node)?;
        if let Some(page) = &mut doc.scripting {
            page.begin_job();
            page.notify_user_activation();
        }
        let sent = send(doc, node, "mousedown", pointer.mouse);
        let prevented = sent.prevented;
        merge(out, sent);
        self.pressed = Some(Pressed { id, node, prevented });
        (!leaving(doc)).then_some(prevented)
    }

    /// Sends `mouseup` and gives the target of the click that follows.
    /// None means that the page is leaving.
    pub(super) fn mouse_up(
        &mut self, doc: &mut PageDocument, press: InputId, pointer: Option<Pointer>, out: &mut Outcome,
    ) -> Option<Option<(usize, NativeMouseEvent)>> {
        let pressed = self.pressed.take().filter(|pressed| pressed.id == press);
        let (Some(pressed), Some(pointer)) = (pressed, pointer) else { return Some(None); };
        let Some(node) = receiver(&doc.document, pointer.node) else { return Some(None); };
        if let Some(page) = &mut doc.scripting { page.begin_job(); }
        merge(out, send(doc, node, "mouseup", pointer.mouse));
        out.prevented = false;
        if leaving(doc) { return None; }
        Some(click_target(&doc.document, pressed.node, node).map(|node| (node, pointer.mouse)))
    }

    /// A press and a release on different parts of one control or of its
    /// label still work on that control.
    pub(super) fn joined_target(
        doc: &PageDocument, press: Target, release: Target, click: Option<(usize, NativeMouseEvent)>,
    ) -> Option<Target> {
        if press == release { return Some(release); }
        let control = control_of(release).filter(|&control| control_of(press) == Some(control))?;
        let (node, _) = click?;
        if label_source(&doc.document, node, control).is_some() {
            return Some(Target::Label { node, control });
        }
        doc.document.nodes.ancestors(node).any(|node| node == control).then_some(Target::Control(control))
    }
}

/// A click that starts nothing of the browser's own.
pub(super) fn plain_click(doc: &mut PageDocument, click: Option<(usize, NativeMouseEvent)>, out: &mut Outcome) {
    let Some((node, mouse)) = click else { return; };
    let name = if mouse.input.button == 0 { "click" } else { "auxclick" };
    merge(out, send(doc, node, name, mouse));
}

/// Every second click of a series is also a double click.
pub(super) fn double_click(doc: &mut PageDocument, click: Option<(usize, NativeMouseEvent)>, out: &mut Outcome) {
    let Some((node, mouse)) = click.filter(|(_, mouse)| {
        mouse.input.button == 0 && mouse.detail != 0 && mouse.detail % 2 == 0
    }) else { return; };
    if leaving(doc) || !doc.document.nodes.connected(node) { return; }
    let prevented = out.prevented;
    merge(out, send(doc, node, "dblclick", mouse));
    out.prevented = prevented;
}

/// The click of a control. It names the element inside the control that the
/// mouse met.
pub(super) fn control_click(
    doc: &mut PageDocument, control: usize, click: Option<(usize, NativeMouseEvent)>,
) -> Outcome {
    let clickable = doc.forms.controls.get(&control)
        .is_some_and(|control| !matches!(control.kind, Kind::Hidden | Kind::Unsupported));
    let click = click.filter(|&(node, _)| clickable && doc.document.nodes.ancestors(node).any(|node| node == control));
    match click {
        Some((node, mouse)) => send(doc, node, "click", mouse),
        // A key or a label clicks the control without a place or a count.
        None if clickable => send(doc, control, "click", NativeMouseEvent { input: AnchorMouseInput::default(), detail: 0 }),
        None => Outcome::default(),
    }
}

pub(super) fn target_at(viewport: &dyn ShownContent, x: i32, y: i32) -> Target {
    let node = viewport.element_node_at(x, y);
    if let Some(control) = viewport.control_at(x, y) {
        return match node {
            Some(node) if node != control => Target::Label { node, control },
            _ => Target::Control(control),
        };
    }
    if let Some(link) = viewport.link_node_at(x, y) { return Target::Link(link); }
    node.map_or(Target::Background, Target::Content)
}

impl App {
    /// The keys and the screen position that belong to the next press.
    pub(in super::super) fn set_press_mouse(&mut self, input: AnchorMouseInput) {
        self.native_input.press_mouse = Some(input);
    }

    fn page_mouse(&self, mut input: AnchorMouseInput, x: i32, y: i32) -> AnchorMouseInput {
        input.client_x = f64::from(x) / f64::from(self.zoom);
        input.client_y = f64::from(y - self.content_top()) / f64::from(self.zoom);
        input
    }

    /// Counts a press in its series.
    pub(in crate::app) fn count_press(&mut self, x: i32, y: i32, button: u8) -> u8 {
        let at = Instant::now();
        let count = self.native_input.series.filter(|last| {
            last.button == button && at.duration_since(last.at) <= SERIES_TIME
                && last.x.abs_diff(x) <= SERIES_REACH && last.y.abs_diff(y) <= SERIES_REACH
        }).map_or(1, |last| last.count.checked_add(1).unwrap_or(1));
        self.native_input.series = Some(Series { at, x, y, button, count });
        count
    }

    /// When the last press was counted, and its place in the series.
    pub(in crate::app) fn counted_press(&self) -> Option<(Instant, u8)> { self.native_input.series.map(|series| (series.at, series.count)) }

    pub(in crate::app) fn end_series(&mut self) { self.native_input.series = None; }

    /// How many presses without Shift the last series has. The first one places
    /// the caret, and the next ones choose words and paragraphs.
    pub(in crate::app) fn choosing(&self, shift: bool) -> Option<u8> {
        self.native_input.series.map(|series| series.count).filter(|&count| count > 1 && !shift)
    }

    /// What a series of presses chose stays until the mouse leaves its place.
    pub(in crate::app) fn keeps_choice(&self, x: i32, y: i32) -> bool {
        self.native_input.series.is_some_and(|last| last.count > 1 && last.x.abs_diff(x) <= SERIES_REACH && last.y.abs_diff(y) <= SERIES_REACH)
    }

    /// The word or the paragraph of the page at a place.
    pub(in crate::app) fn chosen_text(&self, x: i32, y: i32, clicks: u8) -> Option<crate::app::Selection> {
        use crate::app::TextPoint;
        const REACH: usize = 32_768;
        let point = self.point_at(x, y)?;
        let (page, scroll) = self.displayed_pointer_layout(y)?;
        let run = page.text(point.run)?;
        let y = y - self.content_top() + scroll;
        let (x, across) = run.place(x, y);
        if !(0..run.thickness()).contains(&across) { return None; }
        let x = run.x().saturating_add(x);
        // The nearest edge can be the one behind the character.
        let mut offset = point.offset;
        for first in (0..point.offset).rev() {
            let (left, width) = run.part(first, point.offset);
            if width == 0 { continue; }
            if (left..left.saturating_add(width)).contains(&x) { offset = first; }
            break;
        }
        // The lines of one paragraph, with the spaces that stand between runs.
        let first = (1..=point.run).rev().scan(0, |length, at| {
            *length += page.text(at - 1)?.text().len();
            (page.text(at)?.separator() != "\n" && *length <= REACH).then_some(at - 1)
        }).last().unwrap_or(point.run);
        let (mut text, mut places, mut place) = (Vec::new(), Vec::new(), 0);
        for (index, run) in texts(page).skip(first) {
            if index > first {
                if index > point.run && (run.separator() == "\n" || text.len() - place > REACH) { break; }
                text.extend(run.separator().chars());
                places.resize(text.len(), None);
            }
            if index == point.run { place = text.len() + offset; }
            text.extend(run.text().chars());
            places.extend((0..text.len() - places.len()).map(|offset| Some(TextPoint { run: index, offset })));
        }
        let range = if clicks == 2 { crate::text_words::around(&text, place) } else { 0..text.len() };
        let mut own = places.get(range)?.iter().flatten();
        let start = *own.next()?;
        let end = own.next_back().copied().unwrap_or(start);
        Some(crate::app::Selection { start, end: TextPoint { offset: end.offset + 1, ..end } })
    }

    /// Counts the press in its series and describes it.
    pub(super) fn press_pointer(&mut self, node: Option<usize>, x: i32, y: i32, shift: bool, button: u8) -> Pointer {
        let input = self.native_input.press_mouse.take().unwrap_or(AnchorMouseInput {
            shift, screen_x: f64::from(x), screen_y: f64::from(y), ..Default::default()
        });
        let count = self.count_press(x, y, button);
        let input = AnchorMouseInput { button, ..self.page_mouse(input, x, y) };
        Pointer { node, mouse: NativeMouseEvent { input, detail: count }, moved: false }
    }

    /// Describes the release of the last press.
    pub(super) fn release_pointer(
        &self, node: Option<usize>, x: i32, y: i32, input: AnchorMouseInput, moved: bool,
    ) -> Option<Pointer> {
        if !input.screen_x.is_finite() || !input.screen_y.is_finite() { return None; }
        let detail = self.native_input.series.map_or(1, |series| series.count);
        Some(Pointer { node, mouse: NativeMouseEvent { input: self.page_mouse(input, x, y), detail }, moved })
    }

    /// A script stopped the press, so the text selection stays as it was.
    pub(super) fn keep_selection(&mut self, id: Option<InputId>) {
        let Some((_, selection)) = self.native_input.selection_before.take().filter(|(press, _)| Some(*press) == id)
            else { return; };
        self.selection = selection;
        if matches!(self.drag, Drag::Text { .. }) { self.drag = Drag::None; }
    }
}

#[cfg(test)]
#[path = "app_page_pointer_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "app_focusable_tests.rs"]
mod focusable_tests;

#[cfg(test)]
#[path = "app_pressed_state_tests.rs"]
mod pressed_state_tests;

#[cfg(test)]
#[path = "app_user_validity_tests.rs"]
mod user_validity_tests;

#[cfg(test)]
#[path = "app_autofocus_tests.rs"]
mod autofocus_tests;
