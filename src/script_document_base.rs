//! The address that relative addresses of the page start from. The first
//! `base` element with an address decides it, and else the page's own address.
//! https://html.spec.whatwg.org/multipage/urls-and-fetching.html#document-base-url
use super::*;
use super::script_resources::DynamicScript;

impl Document {
    /// The address that an HTML `base` element names.
    pub(super) fn base_address(&self, node: usize) -> Option<&str> {
        if self.nodes[node].namespace != crate::html::Namespace::Html || tag(self, node) != "base" { return None; }
        self.attr(node, "href")
    }

    /// The first `base` element of the document that names an address.
    pub(crate) fn first_base(&self) -> Option<usize> {
        let mut next = Some(0);
        while let Some(node) = next {
            if self.base_address(node).is_some() { return Some(node); }
            next = self.next_active(node);
        }
        None
    }

    /// Base elements of the markup that are not in the document yet.
    pub(super) fn unreached_bases(&self) -> Vec<usize> {
        (0..self.nodes.len()).filter(|&node| self.base_address(node).is_some() && !self.nodes.connected(node)).collect()
    }
}

/// The addresses that the pictures of the markup start from. An image settles
/// its address before the next script runs. A `base` element that comes later
/// has no effect on it.
/// https://html.spec.whatwg.org/multipage/images.html#update-the-image-data
pub(crate) struct PictureBases {
    page: crate::navigation::Location,
    base: crate::navigation::Location,
    /// The last script before the base element. Images before it start from
    /// the address of the page.
    script: Option<usize>,
}

impl PictureBases {
    pub(crate) fn new(doc: &Document, page: &crate::navigation::Location, base: &crate::navigation::Location) -> Self {
        let first = doc.first_base().filter(|_| page.url.is_some() || page.path.is_some());
        let script = first.and_then(|first| (0..first).rev().find(|&node| crate::html::html_name(&doc.nodes[node]) == "script"));
        Self { page: page.clone(), base: base.clone(), script }
    }

    pub(crate) fn of(&self, image: usize) -> &crate::navigation::Location {
        if self.script.is_some_and(|script| image < script) { &self.page } else { &self.base }
    }
}

/// The files of the markup that the page has asked for before its first
/// script. A script can move the base before the parser reaches the elements.
pub(super) struct AskedFiles {
    /// Images, scripts and sheets that the parser has not reached yet.
    nodes: Vec<usize>,
    pictures: PictureBases,
    first: Option<usize>,
    network: Option<crate::loader::ParserNetwork>,
    /// Scripts with `async` that arrived before the parser reached them.
    early: Vec<(DynamicScript, script_resources::OrderedResult)>,
}

impl AskedFiles {
    /// The caller has the whole markup in its place.
    pub(super) fn new(doc: &Document, page: &crate::navigation::Location, base: &crate::navigation::Location,
        mut nodes: Vec<usize>, network: Option<crate::loader::ParserNetwork>) -> Self
    {
        nodes.extend((0..doc.nodes.len()).filter(|&node| crate::html::html_name(&doc.nodes[node]) == "img"));
        Self { nodes, pictures: PictureBases::new(doc, page, base), first: doc.first_base(), network, early: Vec::new() }
    }

    /// The parser has gone back to its first script.
    pub(super) fn rewound(mut self, doc: &Document) -> Self {
        self.nodes.retain(|&node| !doc.nodes.connected(node));
        self
    }

    /// The address that the request for this element started from.
    fn asked(&self, doc: &Document, node: usize) -> &crate::navigation::Location {
        if tag(doc, node) == "img" { return self.pictures.of(node); }
        let (page, base) = (&self.pictures.page, &self.pictures.base);
        if self.first.is_none_or(|first| first < node) || page.url.is_none() && page.path.is_none() { base } else { page }
    }

    /// Keeps the answer for a script that is not in the document yet.
    pub(super) fn keep(&mut self, request: &DynamicScript, answer: script_resources::OrderedResult) { self.early.push((request.clone(), answer)); }

    pub(super) fn awaits(&self, doc: &Document, node: usize) -> bool { !doc.nodes.connected(node) && self.nodes.contains(&node) }
}

impl State {
    /// Nothing of the markup is left for the parser. A script with `async`
    /// that it has not reached never runs, and the page does not wait for it.
    pub(super) fn end_markup(&mut self) {
        let Some(files) = self.writing.rest.take().and_then(|rest| rest.files) else { return };
        let mut given_up = files.early.len();
        for node in files.nodes {
            if !self.writing.owns(node) { given_up += self.dynamic.give_up(node); }
        }
        self.dynamic.in_flight = self.dynamic.in_flight.saturating_sub(given_up);
        if given_up != 0 { self.dynamic.ordered_retry = Some(Instant::now()); }
    }

    fn release_scripts(&mut self, scripts: Vec<(DynamicScript, script_resources::OrderedResult)>) {
        if scripts.is_empty() { return; }
        self.dynamic.reached.extend(scripts);
        self.dynamic.ordered_retry = Some(Instant::now());
    }
}

impl Page {
    /// The parser has reached some elements of the markup. A file that they
    /// name now has another address when a script has moved the base.
    pub(super) fn follow_parsed_files(&mut self, doc: &mut Document, forms: &mut Forms) {
        let mut bridge = Bridge { doc: &mut *doc, forms: &mut *forms, state: &mut self.state };
        bridge.follow_parsed_bases();
        if bridge.ask_for_moved_files() { self.choose_images(doc, forms); }
    }
}

impl Bridge<'_> {
    /// Whether images have to choose again.
    fn ask_for_moved_files(&mut self) -> bool {
        let Some(base) = self.state.dynamic.base.clone().or_else(|| self.state.location.as_ref().map(|location| location.source.clone())) else { return false };
        let Some(rest) = &mut self.state.writing.rest else { return false };
        let new_base = rest.new_base.take();
        let Some(files) = &mut rest.files else { return false };
        // An image settles its address before the next script, the others at
        // their end tag.
        let before = |node: usize, image: bool| new_base.as_ref().filter(|&&(first, _)| !image && node < first).map(|(_, before)| before);
        let doc = &*self.doc;
        let reached: Vec<_> = files.nodes.extract_if(.., |node| doc.nodes.connected(*node)).collect();
        if reached.is_empty() { return false; }
        let moved: Vec<_> = reached.iter().copied().filter(|&node| {
            let asked = files.asked(doc, node);
            let base = before(node, tag(doc, node) == "img").unwrap_or(&base);
            asked != base && names_another_file(doc, node, asked, base)
        }).collect();
        let network = files.network.clone();
        let mut early = Vec::new();
        for (request, answer) in std::mem::take(&mut files.early) {
            if !doc.nodes.connected(request.node) { files.early.push((request, answer)); continue; }
            // Nothing else ends the request that this answer belongs to.
            if moved.contains(&request.node) { self.state.dynamic.in_flight = self.state.dynamic.in_flight.saturating_sub(1); }
            else { early.push((request, answer)); }
        }
        self.state.release_scripts(early);
        let mut images = Vec::new();
        for node in moved {
            let Some(network) = network.as_ref().filter(|_| tag(self.doc, node) != "img") else { images.push(node); continue };
            // The request starts from the base of its place.
            let now = self.state.dynamic.base.clone();
            if let Some(before) = before(node, false) { self.state.dynamic.base = Some(before.clone()); }
            let asked = if html_script_element(self.doc, node) || tag(self.doc, node) == "script" {
                self.ask_for_moved_script(node, network.clone());
                Ok(())
            } else {
                self.ask_for_moved_sheet(node, network)
            };
            self.state.dynamic.base = now;
            if let Err(error) = asked { self.state.log(&format!("CSS node {node} did not load: {error}")); }
        }
        images.retain(|&node| tag(self.doc, node) == "img");
        if images.is_empty() { return false; }
        if let Err(error) = self.reserve_undecided(images.len()) { self.state.error("Images behind a script", &error); return false; }
        for node in images { self.state.images.undecided.push(node); }
        true
    }

    /// Admits the walks before and after the change, and the new address.
    pub(super) fn prepare_base_change(&mut self) -> Result<Option<usize>, String> {
        self.state.work(self.doc.nodes.len().saturating_mul(3))?;
        let longest = (0..self.doc.nodes.len()).filter_map(|node| self.doc.base_address(node)).max_by_key(|address| address.len()).unwrap_or("");
        let cost = dom_compat::url_copy_cost(longest, self.state.location.as_ref().map(|location| &location.source))?;
        self.state.work(cost)?;
        self.state.copies(cost.saturating_mul(2))?;
        Ok(self.doc.first_base())
    }

    /// Follows a change of the elements in `changed`. An element that stays in
    /// charge keeps the address it had, also after the page changed its own.
    pub(super) fn commit_base_change(&mut self, old: Option<usize>, changed: &[usize]) {
        let new = self.doc.first_base();
        if new != old || new.is_some_and(|node| changed.contains(&node)) { self.follow_base(new); }
    }

    /// The parser has gone on. A base element that it reached counts from here.
    pub(super) fn follow_parsed_bases(&mut self) {
        let Some(rest) = &mut self.state.writing.rest else { return };
        let doc = &*self.doc;
        let reached: Vec<_> = rest.bases.extract_if(.., |node| doc.nodes.connected(*node)).collect();
        if reached.is_empty() { return; }
        if let Some(first) = self.doc.first_base().filter(|first| reached.contains(first)) {
            let before = self.state.dynamic.base.clone();
            self.follow_parsed_base(Some(first), first);
            if let Some(rest) = &mut self.state.writing.rest { rest.new_base = before.map(|before| (first, before)); }
        }
    }

    /// The same for a base element of the markup. Only the policies before
    /// `node` count for it.
    pub(super) fn follow_parsed_base(&mut self, base: Option<usize>, node: usize) {
        // A document without an address of its own keeps the one that it got.
        if self.state.location.as_ref().is_some_and(|location| location.source.url.is_some() || location.source.path.is_some()) {
            self.take_base(base, node);
        }
    }

    /// Takes the address of this base element, or the page's own without one.
    pub(super) fn follow_base(&mut self, base: Option<usize>) { self.take_base(base, usize::MAX); }

    fn take_base(&mut self, base: Option<usize>, policy_node: usize) {
        let Some(own) = self.state.location.as_ref().map(|location| location.source.clone()) else { return };
        let named = base.and_then(|node| {
            let address = self.doc.base_address(node)?;
            let target = crate::navigation::resolve(address, &own)
                .and_then(|target| self.state.dynamic.policy.allows_base(policy_node, &target).map(|()| target));
            match target {
                Ok(target) => Some(target),
                Err(error) => { self.state.log(&format!("BASE skipped: {error}")); None }
            }
        });
        self.state.history.document_base = named.is_none();
        self.state.dynamic.base = Some(named.unwrap_or(own));
        self.state.dynamic.base_changed = true;
        self.state.layout_changed();
    }
}

/// Whether the element names another file from `new` than it did from `old`.
fn names_another_file(doc: &Document, node: usize, old: &crate::navigation::Location, new: &crate::navigation::Location) -> bool {
    let address = |name: &str| doc.attr(node, name).is_some_and(|raw| crate::navigation::resolve(raw, old).ok() != crate::navigation::resolve(raw, new).ok());
    let picture = || doc.attr(node, "srcset").is_some() || doc.nodes.parent(node).is_some_and(|parent| tag(doc, parent) == "picture");
    match crate::html::resource_name(&doc.nodes[node]) {
        "script" => address("src") || address("href") || address("xlink:href"),
        "img" => address("src") || picture(),
        "link" => address("href"),
        // Imports and instructions name their files in their text.
        _ => true,
    }
}

impl Page {
    /// The address that relative addresses start from, and whether it is the
    /// address of the page itself.
    pub(crate) fn document_base(&self) -> Option<(crate::navigation::Location, bool)> {
        self.state.dynamic.base.clone().map(|base| (base, self.state.history.document_base))
    }

    /// Whether a script changed the base since the last call.
    pub(crate) fn take_base_change(&mut self) -> bool { std::mem::take(&mut self.state.dynamic.base_changed) }
}

#[cfg(test)]
#[path = "script_document_base_tests.rs"]
mod tests;
