//! State owned by one installed document and the page turns that mutate it.

use super::App;
use crate::csp::PolicySet;
use crate::forms::Forms;
use crate::html::Document;
use crate::loader::Script;
use crate::scripting::{Outcome, Page};

pub(crate) struct PageDocument {
    pub(crate) document: Document,
    pub(crate) forms: Forms,
    pub(crate) scripting: Option<Page>,
}

impl PageDocument {
    pub(crate) fn new(document: Document) -> Self {
        let forms = Forms::new(&document);
        Self { document, forms, scripting: None }
    }

    pub(crate) fn turn(&mut self) -> PageTurn<'_> {
        PageTurn {
            document: &mut self.document,
            forms: &mut self.forms,
            scripting: &mut self.scripting,
        }
    }
}

pub(crate) struct PageTurn<'a> {
    document: &'a mut Document,
    forms: &'a mut Forms,
    scripting: &'a mut Option<Page>,
}

impl PageTurn<'_> {
    pub(super) fn install(self, next: PageDocument) {
        *self.scripting = next.scripting;
        *self.document = next.document;
        *self.forms = next.forms;
    }

    pub(crate) fn start_before_load(
        self,
        mut page: Page,
        sources: &[Script],
        policy: &PolicySet,
    ) -> Outcome {
        let outcome = page.start_before_load(self.document, self.forms, sources, policy);
        *self.scripting = Some(page);
        outcome
    }

    pub(crate) fn finish_loading(self) -> Option<Outcome> {
        self.scripting.as_mut().map(|page| page.finish_loading(self.document, self.forms))
    }

    pub(crate) fn start_native_page(
        self,
        mut page: Page,
        sources: &[Script],
        policy: &PolicySet,
    ) -> Outcome {
        let outcome = page.start_native_page(self.document, self.forms, sources, policy);
        *self.scripting = Some(page);
        outcome
    }

    pub(crate) fn poll_timer(self) -> Option<Outcome> {
        self.scripting.as_mut()?.poll_timer(self.document, self.forms)
    }

    pub(crate) fn poll_native_startup(self) -> Option<Outcome> {
        self.scripting.as_mut()?.poll_native_startup(self.document, self.forms)
    }
}

impl App {
    pub(super) fn page_document_turn(&mut self) -> PageTurn<'_> {
        PageTurn {
            document: &mut self.document,
            forms: &mut self.forms,
            scripting: &mut self.scripting,
        }
    }
}
