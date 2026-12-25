//! Test observations run on the document owner. Native browser code uses
//! typed commands and never waits for the document on the window thread.
use super::{App, Command, Refusal};
use crate::{forms::Forms, html::Document, scripting::Page};
use std::sync::mpsc;
use std::time::{Duration, Instant};

impl App {
    #[track_caller]
    pub(crate) fn test_wait_for_native_page(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(12);
        loop {
            self.poll_load();
            self.poll_page_timer();
            if !self.is_loading() { return; }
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
