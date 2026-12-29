//! Test observations run on the document owner. Native browser code uses
//! typed commands and never waits for the document on the window thread.
use super::{App, Command, Refusal};
use crate::{forms::Forms, html::Document, scripting::Page};
use std::sync::mpsc;
use std::time::{Duration, Instant};

impl App {
    /// The page and its files are loaded, and nothing that it asked for is on
    /// its way. Unlike `!is_loading()`, this does not need a moment without
    /// any work, which a page with a short interval may never have.
    pub(crate) fn test_page_loaded(&self) -> bool {
        !self.is_navigation_loading() && !self.page_images_pending() && !self.native_resources_pending()
            && self.dynamic_pending == 0 && self.pending_stylesheets == 0 && self.pending_images.is_empty() && !self.responsive_images.pending()
    }

    /// The page starts a task now, or has done so and its result is on the way.
    fn test_turn_is_due(&self) -> bool {
        self.native_page.test_deadline().is_some_and(|due| due <= Instant::now()) && !self.script_jobs_paused()
    }

    #[track_caller]
    pub(crate) fn test_wait_for_native_page(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(12);
        loop {
            self.poll_load();
            self.poll_page_timer();
            if !self.is_loading() && !self.test_turn_is_due() { return; }
            assert!(Instant::now() < deadline, "Document did not settle: {}", self.status);
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[track_caller]
    pub(crate) fn test_page_read<R: Send + 'static>(
        &mut self, read: impl FnOnce(&Document, &Forms, Option<&Page>) -> R + Send + 'static,
    ) -> R {
        if !self.native_page_active() && self.pending.is_some() {
            self.test_wait_for_native_page();
        }
        let Some(page_key) = self.native_page_key() else {
            return read(&self.document, &self.forms, self.scripting.as_ref());
        };
        let (send, receive) = mpsc::channel();
        let mut command = Command::ObserveDocument(page_key, Box::new(move |page| {
            let _ = send.send(read(&page.document, &page.forms, page.scripting.as_ref()));
        }));
        let deadline = Instant::now() + Duration::from_secs(12);
        loop {
            match self.try_native_page_command(command) {
                Ok(_) => break,
                Err((Refusal::Busy, retry)) => command = retry,
                Err((reason, _)) => panic!("Cannot observe the current test document: {reason:?}"),
            }
            self.poll_load();
            assert!(Instant::now() < deadline, "Document observation was not admitted");
            std::thread::yield_now();
        }
        receive.recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .expect("The test document owner did not return its observation")
    }
}
