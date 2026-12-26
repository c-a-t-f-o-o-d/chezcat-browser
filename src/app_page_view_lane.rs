//! The view that a window wants from its page. It stays on the window side,
//! which can still change it, until the page thread asks for the newest one.
//! The page draws from a copy of its own.
use super::ViewportRequest;
use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
pub(super) struct ViewLane(Arc<Mutex<Option<ViewportRequest>>>);

impl ViewLane {
    /// Ask for this view in place of one that the page has not taken yet.
    pub(super) fn ask(&self, view: ViewportRequest) -> Result<(), &'static str> {
        let old = self.0.lock().map_err(|_| "Page viewport mailbox is unavailable.")?.replace(view);
        // Nobody waits while the old view goes.
        drop(old);
        Ok(())
    }

    /// Change the view that the page has not taken yet, if there is one.
    pub(super) fn change<R>(&self, change: impl FnOnce(&mut ViewportRequest) -> R) -> Option<R> {
        self.0.lock().ok()?.as_mut().map(change)
    }

    /// The page takes the newest view.
    pub(super) fn take(&self) -> Result<Option<ViewportRequest>, &'static str> {
        let view = self.0.lock().map_err(|_| "Page viewport mailbox is unavailable.")?.take();
        #[cfg(test)]
        let view = view.map(crate::wire::across);
        Ok(view)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;

    #[test]
    fn the_page_takes_a_copy_of_the_newest_view_once() {
        let mut app = App::new();
        app.styles.insert(3, "p{color:red}".into());
        let views = ViewLane::default();
        let page = views.clone();
        assert!(page.take().unwrap().is_none() && views.change(|_| ()).is_none());
        views.ask(app.capture_viewport_request(4, None).unwrap()).unwrap();
        views.ask(app.capture_viewport_request(5, None).unwrap()).unwrap();
        // The window can scroll a view that still waits.
        app.scroll = 7;
        assert_eq!(views.change(|view| view.update_pending_scroll(&app, 6)), Some(true));
        assert_eq!(views.change(|view| view.update_pending_scroll(&app, 9)), Some(false));
        let inputs = views.change(|view| view.inputs()).unwrap();
        let taken = page.take().unwrap().unwrap();
        assert_eq!((taken.number(), taken.inputs().scroll_place()), (6, (0, 7)));
        // Nothing of it is shared with the window any more.
        assert!(!Arc::ptr_eq(&inputs, &taken.inputs()));
        assert!(page.take().unwrap().is_none() && views.change(|_| ()).is_none());
    }
}
