//! Explicit native submission of the browser's own start-page search field.
use super::{App, Drag, START};
use crate::forms::{Forms, Kind};
use crate::html::{Document, Namespace, NodeKind};
use crate::navigation::Location;
use std::sync::OnceLock;

const FORM: &str = "chezcat-home-search";
const QUERY: &str = "chezcat-home-query";
const SUBMIT: &str = "chezcat-home-submit";

pub(super) fn source_authorized(raw: &str, location: &Location, home: &Location) -> bool {
    if raw != START || location.url.is_some() { return false; }
    match &location.path {
        None => location.root.is_none(),
        Some(path) => home.url.is_none() && home.path.as_ref() == Some(path)
            && home.root == location.root,
    }
}

/// Populate the trusted homepage before layout without changing its source
/// identity or node indices. This exposes no version API to ordinary pages.
pub(super) fn populate_build_version(document: &mut Document) {
    let Some(label) = unique_id(document, "chezcat-home-build-version") else { return; };
    let [text] = document.nodes[label].children.as_slice() else { return; };
    let text = *text;
    if matches!(document.nodes[text].kind, NodeKind::Text(_)) {
        document.nodes.set_text(text, crate::build_identity::current().display_version().into());
    }
}

#[derive(Clone, Copy)]
struct Controls {
    form: usize,
    query: usize,
    submit: usize,
}

fn unique_id(document: &Document, name: &str) -> Option<usize> {
    let mut found = document.nodes.iter().enumerate()
        .filter_map(|(node, _)| (document.attr(node, "id") == Some(name)).then_some(node));
    let node = found.next()?;
    found.next().is_none().then_some(node)
}

fn source_controls() -> &'static [Option<Controls>; 3] {
    static CONTROLS: OnceLock<[Option<Controls>; 3]> = OnceLock::new();
    fn capture(document: &Document) -> Option<Controls> {
        Some(Controls {
            form: unique_id(document, FORM)?,
            query: unique_id(document, QUERY)?,
            submit: unique_id(document, SUBMIT)?,
        })
    }
    CONTROLS.get_or_init(|| {
        // The bootstrap parser and the full document loader retain different
        // structural nodes. Bind each representation to these same source bytes.
        let bootstrap = capture(&crate::html::parse(START));
        let loaded = |scripting| crate::html::parse_loaded_document_with_scripting(
            START, scripting, &|| Ok(()),
        ).ok().and_then(|document| capture(&document));
        [bootstrap, loaded(false), loaded(true)]
    })
}

fn element(document: &Document, node: usize, name: &str) -> bool {
    document.nodes.get(node).is_some_and(|entry| entry.namespace == Namespace::Html
        && matches!(&entry.kind, NodeKind::Element { tag, .. } if tag == name))
}

/// This only reads a value. The caller must first supply host-owned homepage
/// authority; document IDs or an action URL alone never grant browser search.
pub(super) fn submitted_value(
    document: &Document, forms: &Forms, owner: usize, submitter: Option<usize>,
) -> Result<Option<String>, String> {
    let changed = || "The start-page search form changed. Reload the home page to use it.".to_owned();
    let actual = (unique_id(document, FORM), unique_id(document, QUERY), unique_id(document, SUBMIT));
    let sources = source_controls();
    let Some(controls) = sources.iter().flatten().copied().find(|controls|
        owner == controls.form
            && actual == (Some(controls.form), Some(controls.query), Some(controls.submit)))
    else {
        return if actual.0 == Some(owner) || sources.iter().flatten().any(|controls| controls.form == owner) {
            Err(changed())
        } else { Ok(None) };
    };
    let unchanged = element(document, controls.form, "form")
        && element(document, controls.query, "input")
        && element(document, controls.submit, "button")
        && document.attr(controls.form, "action") == Some("about:home")
        && document.attr(controls.form, "method") == Some("get")
        && document.attr(controls.form, "target").is_none()
        && document.attr(controls.query, "type") == Some("search")
        && document.attr(controls.query, "name") == Some("q")
        && document.attr(controls.submit, "type") == Some("submit")
        && ["formaction", "formmethod", "formenctype", "formtarget"]
            .into_iter().all(|name| document.attr(controls.submit, name).is_none());
    let connected = [controls.form, controls.query, controls.submit].into_iter()
        .try_fold(true, |all, node| document.connected_fragment_element(node, || Ok(()))
            .map(|connected| all && connected))?;
    let query = forms.controls.get(&controls.query).filter(|control|
        control.owner == Some(owner) && control.kind == Kind::Text
            && !control.disabled && !control.password && control.name == "q");
    let button = forms.controls.get(&controls.submit).filter(|control|
        control.owner == Some(owner) && control.kind == Kind::Submit && !control.disabled);
    if !unchanged || !connected || query.is_none() || button.is_none()
        || submitter.is_some_and(|node| node != controls.submit)
    {
        return Err(changed());
    }
    // Preserve raw Unicode and percent signs. The same address-bar operation
    // classifies the input and encodes a search exactly once at final admission.
    Ok(Some(query.unwrap().value.text()))
}

impl App {
    pub(super) fn home_search_authorized(&self) -> bool {
        source_authorized(&self.raw, &self.location, &self.home_location)
    }

    pub(super) fn submit_home_search(&mut self, owner: usize, submitter: Option<usize>) -> bool {
        if !self.home_search_authorized() { return false; }
        match submitted_value(&self.document, &self.forms, owner, submitter) {
            Ok(Some(input)) => {
                self.apply_home_search(&self.location.clone(), &input);
                true
            }
            Ok(None) => false,
            Err(error) => { self.error(error); true }
        }
    }

    pub(super) fn apply_home_search(&mut self, current: &Location, input: &str) {
        if current != &self.location || !self.home_search_authorized() { return; }
        self.apply_validation_report(None);
        self.drag = Drag::None;
        // Resolve the current setting here, after a worker result has returned.
        // No provider name, template or preference is exposed to page script.
        self.submit_address_bar(input);
    }
}
