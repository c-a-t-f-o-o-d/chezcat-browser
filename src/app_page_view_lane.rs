//! What a window asks its page to show. The page keeps the view and draws from
//! it. While the frame of a view has not come, the window sends only what
//! scrolling changes, however often the user turns the wheel.
use super::super::page_presentation::{Scroll, ViewPlace, ViewportRequest};
use super::super::page_worker::page_inbox::{line, Inbox, Message, Sender};
use crate::loader::numbered::Side;
use crate::app::App;
use std::cell::RefCell;

pub(super) enum Ask {
    View(Box<ViewportRequest>),
    /// Move the view that was asked for last.
    Scroll(Scroll),
}

crate::wire::wire!(enum Ask { View(view), Scroll(scroll) });

impl Message for Ask {
    fn meet(self, waiting: Self) -> (Self, Option<Self>) {
        match (self, waiting) {
            (Ask::Scroll(scroll), Ask::View(mut view)) => {
                view.scroll(scroll);
                (Ask::View(view), None)
            }
            (new, old) => (new, Some(old)),
        }
    }

    #[cfg(test)]
    fn across(self, side: Side) -> Self { crate::wire::across_line(side, self) }
}

/// For the page.
impl Ask {
    pub(super) fn apply(self, view: &mut Option<ViewportRequest>) {
        match self {
            Ask::View(new) => *view = Some(*new),
            Ask::Scroll(scroll) => if let Some(view) = view { view.scroll(scroll); },
        }
    }
}

/// The end of the window.
pub(super) struct ViewLane {
    page: Sender<Ask>,
    /// The view that the window waits for, and the number of its last change.
    asked: RefCell<Option<(ViewPlace, u64)>>,
    #[cfg(test)]
    pub(super) pause: Pause,
}

/// Holds the page thread once, right after it has looked for a view.
#[cfg(test)]
#[derive(Clone, Default)]
pub(super) struct Pause(std::sync::Arc<std::sync::Mutex<Option<Gate>>>);
#[cfg(test)]
type Gate = (std::sync::mpsc::Sender<()>, std::sync::mpsc::Receiver<()>);

#[cfg(test)]
impl Pause {
    /// What tells that the page waits, and what lets it go on.
    pub(super) fn next(&self) -> (std::sync::mpsc::Receiver<()>, std::sync::mpsc::Sender<()>) {
        let ((waits, seen), (go, gate)) = (std::sync::mpsc::channel(), std::sync::mpsc::channel());
        *self.0.lock().unwrap() = Some((waits, gate));
        (seen, go)
    }

    pub(super) fn pass(&self) {
        let gate = self.0.lock().unwrap().take();
        if let Some((waits, gate)) = gate {
            let _ = waits.send(());
            let _ = gate.recv_timeout(std::time::Duration::from_secs(10));
        }
    }
}

impl ViewLane {
    pub(super) fn new(side: Side) -> (Self, Inbox<Ask>) {
        let (page, inbox) = line(side);
        (Self { page, asked: RefCell::default(), #[cfg(test)] pause: Pause::default() }, inbox)
    }

    /// The end of a window whose page is in another process.
    pub(super) fn there(page: crate::loader::page_process::lines::Speaker, side: Side) -> Self {
        Self { page: Sender::there(side, move |ask| { page.say(&ask); }), asked: RefCell::default(), #[cfg(test)] pause: Pause::default() }
    }

    /// Ask for this view in place of every one before it.
    pub(super) fn ask(&self, view: ViewportRequest) {
        *self.asked.borrow_mut() = Some((view.place(), view.number()));
        self.page.send(Ask::View(Box::new(view)));
    }

    /// Scroll the view that the window waits for. Without one, or when more
    /// than its scrolling has changed, the page needs a whole view.
    pub(super) fn scroll(&self, app: &App, revision: u64) -> bool {
        let mut asked = self.asked.borrow_mut();
        let Some((place, last)) = asked.as_mut() else { return false };
        if *place != app.view_place() || last.checked_add(1) != Some(revision) { return false; }
        *last = revision;
        self.page.send(Ask::Scroll(app.capture_scroll(revision)));
        true
    }

    /// The frame that the window waited for has come.
    pub(super) fn arrived(&self) { *self.asked.borrow_mut() = None; }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    /// What the page draws from after it looked into its inbox.
    fn look(inbox: &Inbox<Ask>, view: &mut Option<ViewportRequest>) -> bool {
        inbox.take().map(|ask| ask.apply(view)).is_some()
    }

    fn state(view: &Option<ViewportRequest>) -> (u64, (i32, i32)) {
        let view = view.as_ref().unwrap();
        (view.number(), view.inputs().scroll_place())
    }

    #[test]
    fn the_page_takes_a_copy_of_the_newest_view_once() {
        let mut app = App::new();
        app.styles.insert(3, "p{color:red}".into());
        let (window, page) = ViewLane::new(Side::TEST);
        let mut view = None;
        assert!(!look(&page, &mut view) && !window.scroll(&app, 1));
        window.ask(app.capture_viewport_request(4, None).unwrap());
        window.ask(app.capture_viewport_request(5, None).unwrap());
        // The window can scroll a view that still waits.
        app.scroll = 7;
        assert!(window.scroll(&app, 6));
        assert!(!window.scroll(&app, 9), "a change between them is missing");
        assert!(look(&page, &mut view));
        assert_eq!(state(&view), (6, (0, 7)));
        assert!(!look(&page, &mut view));
    }

    #[test]
    fn views_and_scrolls_survive_as_bytes() {
        use crate::wire::{check, Wire};
        #[cfg(test)]
        use crate::wire::Pick;
        let mut pick = Pick::default();
        for round in 0.. {
            if round >= 60 && pick.unseen().is_empty() { break; }
            assert!(round < 20_000, "never chosen: {:?}", pick.unseen());
            check(&Ask::any(&mut pick), Ask::write, Ask::read);
        }
    }

    #[test]
    fn a_scroll_also_moves_a_view_that_the_page_has_taken() {
        let mut app = App::new();
        let (window, page) = ViewLane::new(Side::TEST);
        let mut view = None;
        window.ask(app.capture_viewport_request(4, None).unwrap());
        assert!(look(&page, &mut view));
        let drawn = view.as_ref().unwrap().inputs();
        for (revision, scroll) in [(5, 20), (6, 50)] {
            app.scroll = scroll;
            assert!(window.scroll(&app, revision));
        }
        assert!(look(&page, &mut view) && !look(&page, &mut view));
        assert_eq!(state(&view), (6, (0, 50)));
        assert_eq!(drawn.scroll_place(), (0, 0), "a frame that is being drawn keeps its place");
        assert!(!Arc::ptr_eq(&drawn, &view.as_ref().unwrap().inputs()));

        // Once its frame is here, the page needs all that changed since.
        window.arrived();
        assert!(!window.scroll(&app, 7) && !look(&page, &mut view));
    }

    #[test]
    fn a_window_that_changed_more_asks_for_a_whole_view() {
        let (window, page) = ViewLane::new(Side::TEST);
        let changes: [fn(&mut App); 4] = [
            |app| app.width += 1, |app| app.zoom *= 2.0, |app| app.script_epoch += 1, |app| app.view = crate::app::View::Source,
        ];
        for change in changes {
            let mut app = App::new();
            window.ask(app.capture_viewport_request(4, None).unwrap());
            change(&mut app);
            assert!(!window.scroll(&app, 5));
            assert_eq!(page.take().map(|ask| matches!(ask, Ask::View(_))), Some(true));
        }
    }

    #[test]
    fn a_page_leaves_out_a_scroll_of_another_document_and_an_older_one() {
        let mut app = App::new();
        let mut view = Some(app.capture_viewport_request(4, None).unwrap());
        app.scroll = 30;
        Ask::Scroll(app.capture_scroll(4)).apply(&mut view);
        app.script_epoch += 1;
        Ask::Scroll(app.capture_scroll(5)).apply(&mut view);
        assert_eq!(state(&view), (4, (0, 0)));
        app.script_epoch -= 1;
        Ask::Scroll(app.capture_scroll(5)).apply(&mut view);
        assert_eq!(state(&view), (5, (0, 30)));
        let mut none = None;
        Ask::Scroll(app.capture_scroll(6)).apply(&mut none);
        assert!(none.is_none());
    }
}
