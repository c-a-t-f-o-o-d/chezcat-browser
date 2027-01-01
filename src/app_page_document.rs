//! State owned by one installed document and the page turns that mutate it.

use super::App;
use crate::csp::PolicySet;
use crate::forms::Forms;
use crate::html::{user_action::By, Document};
use crate::loader::Script;
use crate::navigation::{self, IndicatedPart};
use crate::scripting::{Outcome, Page};

pub(crate) struct PageDocument {
    pub(crate) document: Document,
    pub(crate) forms: Forms,
    pub(crate) scripting: Option<Page>,
    // Keep only reusable inputs on the document's owning thread. New
    // viewport requests must not throw away unchanged syntax or SVG pixels.
    pub(super) stylesheet_cache: Option<crate::css::StylesheetCache>,
    pub(super) viewport_cascade: Option<super::page_presentation::CachedViewportCascade>,
    pub(super) svg: super::inline_svg::WorkerSvg,
    /// The font faces of the last frame.
    pub(super) fonts: crate::fonts::PageFonts,
    pub(super) script_report: Option<std::sync::Arc<str>>,
    /// What the last frame shows.
    pub(super) layout: Option<std::sync::Arc<crate::layout::ViewportLayout>>,
    /// What `layout` was made for, if the next frame can show it again.
    pub(super) laid_out: Option<super::page_presentation::LaidOut>,
    /// Why the scripts of this page could not start.
    pub(super) start_failure: Option<String>,
    pub(super) motion: super::page_motion::PageMotion,
    /// Elements with `autofocus` still wait for the first frame. A page with
    /// scripts sees to them itself.
    pub(super) autofocus: bool,
    /// How many frames were drawn.
    pub(super) frames: u64,
    pub(super) unseen_scroll: Option<UnseenScroll>,
    /// Where the boxes of a page without scripts have scrolled to.
    pub(super) boxes: super::fragment_place::Boxes,
    /// What the pictures of a page without scripts show.
    pub(super) pictures: crate::image_selection::choices::Choices,
}

/// Where a script has scrolled to, until the window has taken a frame that
/// shows it. The window leaves out a frame when it wants another view already.
#[derive(Clone, Copy)]
pub(super) struct UnseenScroll {
    /// The first frame with this place.
    pub(super) frame: u64,
    /// The place that the window had then, across and down.
    pub(super) from: (i32, i32),
    pub(super) to: (i32, i32),
}

impl PageDocument {
    pub(crate) fn new(document: Document) -> Self {
        let forms = Forms::new(&document);
        Self::with_forms(document, forms)
    }

    pub(super) fn with_forms(document: Document, forms: Forms) -> Self {
        Self { document, forms, scripting: None, frames: 0, unseen_scroll: None, boxes: Default::default(), pictures: Default::default(), stylesheet_cache: None, viewport_cascade: None, svg: Default::default(), fonts: Default::default(), script_report: None, layout: None, laid_out: None, start_failure: None, motion: Default::default(), autofocus: false }
    }

    /// The user presses an element, or lets go.
    pub(super) fn press(&mut self, node: Option<usize>, by: By) {
        if self.document.press(node, by) { self.restyle(); }
    }

    /// Scripts see the new styles when they ask.
    pub(super) fn restyle(&mut self) {
        if let Some(page) = &mut self.scripting { page.invalidate_geometry(); }
    }

    /// The runtime for the scripts of this document. Without one the page
    /// stays as it was parsed, and says why.
    pub(super) fn start_scripting(&mut self) -> Option<Page> {
        match start_scripting(&self.document) {
            Ok(page) => Some(page),
            Err(reason) => { self.start_failure = Some(reason); None }
        }
    }

    pub(crate) fn turn(&mut self) -> PageTurn<'_> {
        PageTurn {
            document: &mut self.document,
            forms: &mut self.forms,
            scripting: &mut self.scripting,
        }
    }
}

pub(super) fn start_scripting(document: &Document) -> Result<Page, String> {
    Page::create(start_limits(document)).map_err(|error| format!("Scripts could not start on this page: {error}"))
}

#[cfg(not(test))]
fn start_limits(_: &Document) -> crate::javascript::limits::Limits { crate::javascript::limits::BROWSER }

/// A test page can ask for a start that has too few steps.
#[cfg(test)]
fn start_limits(document: &Document) -> crate::javascript::limits::Limits {
    let mut limits = crate::javascript::limits::BROWSER;
    let steps = (0..document.nodes.len().min(8)).find_map(|node| document.attr(node, "data-test-start-steps"));
    if let Some(steps) = steps { limits.steps = steps.parse().expect("number of steps"); }
    limits
}

pub(crate) struct PageTurn<'a> {
    document: &'a mut Document,
    forms: &'a mut Forms,
    scripting: &'a mut Option<Page>,
}

impl PageTurn<'_> {
    pub(super) fn set_fragment_target(&mut self, target: Option<usize>) -> bool {
        if self.document.fragment_target.get() == target { return false; }
        self.document.fragment_target.set(target);
        if let Some(page) = self.scripting { page.invalidate_geometry(); }
        true
    }

    pub(super) fn select_fragment_target(
        &mut self, fragment: Option<&str>, check: impl Fn() -> Result<(), String>,
    ) -> Result<(IndicatedPart, bool), String> {
        let target = fragment.map_or(Ok(IndicatedPart::Missing), |fragment| {
            navigation::indicated_part(self.document, fragment, &check)
        })?;
        check()?;
        let target_changed = self.set_fragment_target(match target {
            IndicatedPart::Element(node) => Some(node),
            IndicatedPart::Top | IndicatedPart::Missing => None,
        });
        Ok((target, target_changed))
    }

    pub(crate) fn reveal_fragment(
        mut self, fragment: Option<&str>, check: impl Fn() -> Result<(), String>,
    ) -> Result<(IndicatedPart, bool), String> {
        let (target, target_changed) = self.select_fragment_target(fragment, &check)?;
        let IndicatedPart::Element(node) = target else { return Ok((target, target_changed)) };
        let steps = self.document.fragment_reveal_steps(node, &check)?;
        if steps.is_empty() { return Ok((target, target_changed)); }
        let changed = if let Some(page) = self.scripting {
            page.reveal_fragment_ancestors(self.document, self.forms, &steps, &check)?
        } else {
            for step in steps {
                check()?;
                match step {
                    crate::html::AncestorReveal::UntilFound(node) => self.document.remove_hidden_until_found(node),
                    crate::html::AncestorReveal::Details(node) => self.document.open_closed_details(node, &check)?,
                }
            }
            true
        };
        Ok((target, target_changed || changed))
    }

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
