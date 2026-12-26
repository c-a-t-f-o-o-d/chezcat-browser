//! What happens to scripts, resources and controls that leave a tree, and what
//! follows the elements that name or play something for the whole page.
use super::*;

/// What can change with nodes that move, enter or leave.
pub(super) struct Followers {
    /// The base element in charge before the change, if a base is involved.
    base: Option<Option<usize>>,
    /// The change can give the page another title.
    title: bool,
    /// The style elements whose text changes.
    styles: Vec<usize>,
    /// The page's player is among the nodes and was in the document.
    video: bool,
    /// The lists and text areas whose content changes.
    content: Option<forms::ContentPlan>,
    /// Which legend is the first of a fieldset can change.
    legend: bool,
}

impl Bridge<'_> {
    /// The nodes that leave a tree together with `root`. A script that has
    /// started goes on, and one that has not started yet still runs.
    /// https://dom.spec.whatwg.org/#concept-node-remove
    pub(super) fn leaving_subtree(&mut self, root: usize) -> Result<Vec<usize>, String> { self.departing_subtree(root, false) }

    fn departing_subtree(&mut self, root: usize, with_page: bool) -> Result<Vec<usize>, String> {
        let (mut nodes, mut stack) = (Vec::new(), vec![root]);
        while let Some(node) = stack.pop() {
            self.state.work(1)?;
            if !self.doc.nodes[node].children.is_empty() { self.own_template_children(node)?; }
            // The page cannot do without its root.
            if !with_page && self.doc.nodes[node].namespace == crate::html::Namespace::Html && tag(self.doc, node) == "html" {
                let name = prefix(tag(self.doc, node), 64).to_owned();
                return Err(self.state.exception("NotSupportedError", format!("Removing a {name:?} element from the document is not implemented; no tree was changed.")));
            }
            nodes.try_reserve(1).map_err(|_| "Cannot reserve the removed nodes.")?;
            nodes.push(node);
            let children = &self.doc.nodes[node].children;
            stack.try_reserve(children.len()).map_err(|_| "Cannot reserve the removed nodes.")?;
            stack.extend(children.iter().rev());
        }
        Ok(nodes)
    }

    /// The nodes that leave when one child is taken out of its parent. The
    /// pictures that stay behind would have to choose their image again.
    pub(super) fn leaving_child(&mut self, child: usize) -> Result<Vec<usize>, String> {
        if tag(self.doc, child) == "source" {
            if let Some(parent) = self.doc.nodes.parent(child).filter(|&parent| tag(self.doc, parent) == "picture") {
                self.state.work(self.doc.nodes[parent].children.len())?;
                if self.doc.nodes[parent].children.iter().any(|&other| tag(self.doc, other) == "img") {
                    return Err(self.state.exception("NotSupportedError", "Removing a \"source\" element from a picture that keeps its image is not implemented; no tree was changed.".into()));
                }
            }
        }
        self.leaving_subtree(child)
    }

    /// Runs before a change of the tree or of a text. This is the last step for
    /// the elements that follow their content that can fail.
    pub(super) fn prepare_followers(&mut self, change: &forms::ContentChange) -> Result<Followers, String> {
        let (nodes, parent) = (change.nodes, change.parent);
        self.state.work(nodes.len())?;
        let base = if nodes.iter().any(|&node| self.doc.base_address(node).is_some()) { Some(self.prepare_base_change()?) } else { None };
        let title = nodes.iter().any(|&node| self.names_page(node)) || self.renames_page(change);
        if title { self.admit_titles(change)?; }
        let video = self.state.embedded_video.as_ref().is_some_and(|video| self.doc.nodes.connected(video.node) && nodes.contains(&video.node));
        let styles = self.prepare_style_updates(nodes, parent)?;
        let content = self.prepare_form_content(change)?;
        let legend = self.moves_legend(change);
        if legend { self.state.work(self.doc.nodes.len().saturating_add(self.forms.controls.len().saturating_mul(16)))?; }
        Ok(Followers { base, title, styles, video, content, legend })
    }

    /// Runs after the change. Nothing here can fail.
    pub(super) fn commit_followers(&mut self, followers: Followers, nodes: &[usize]) {
        if let Some(old) = followers.base { self.commit_base_change(old, nodes); }
        if followers.title {
            let current = self.doc.title_element(&mut |_| Ok(())).unwrap_or(None);
            let title = current.map_or_else(String::new, |node| script_title_element::displayed_title(self.doc, node));
            self.state.retained = self.state.retained.saturating_sub(self.doc.title.capacity()) + title.capacity();
            self.doc.title = title;
        }
        if let Some(content) = followers.content { self.commit_form_content(content); }
        if followers.legend { self.forms.refresh_disabled(self.doc); }
        self.commit_style_updates(followers.styles);
        if followers.video { self.bound_video_left(); }
    }

    /// A title of the kind that names this document, wherever it is.
    pub(super) fn names_page(&self, node: usize) -> bool {
        tag(self.doc, node) == "title" && self.doc.nodes[node].namespace
            == if self.doc.drawing().is_some() { crate::html::Namespace::Svg } else { crate::html::Namespace::Html }
    }

    /// Checks the allowances for each title that the page can have afterwards.
    fn admit_titles(&mut self, change: &forms::ContentChange) -> Result<(), String> {
        // One walk here and one after the change.
        self.state.work(self.doc.nodes.len().saturating_mul(2))?;
        let mut found: Vec<usize> = change.nodes.iter().copied().filter(|&node| self.names_page(node)).collect();
        if let Some(root) = self.doc.drawing() {
            found.extend(self.doc.nodes[root].children.iter().copied().filter(|&node| self.names_page(node)));
        } else {
            let mut next = Some(0);
            while let Some(node) = next {
                if self.names_page(node) { found.push(node); }
                next = self.doc.next_active(node);
            }
        }
        found.sort_unstable();
        found.dedup();
        let text = |doc: &Document, node: usize| match &doc.nodes[node].kind { NodeKind::Text(text) | NodeKind::Cdata(text) => text.used_bytes(), _ => 0 };
        let mut bytes = 0usize;
        for node in found {
            let mut title = self.title_child_text(node_handle(node), true)?.logical_bytes();
            if change.parent == Some(node) {
                // The new text can be all of the title or join what stays.
                let new = change.nodes[change.leaving..].iter().map(|&node| text(self.doc, node)).sum::<usize>()
                    .saturating_add(change.text.map_or(0, DomString::used_bytes));
                self.state.copies(new.saturating_mul(2))?;
                title = title.saturating_add(new);
                if new > self.state.limits.host.string_bytes { return Err("Document title exceeds the host string allowance.".into()); }
            }
            bytes = bytes.saturating_add(title);
        }
        if let Some(staged) = change.staged { bytes = bytes.saturating_add((1..staged.nodes.len()).map(|node| text(staged, node)).sum()); }
        if self.state.retained.saturating_add(bytes) > self.state.retained_limit { return Err("Title storage allowance exhausted.".into()); }
        Ok(())
    }

    /// Take everything out of the document, with the listeners of the page, and
    /// give it a parser that scripts write into. After an error nothing has
    /// changed. The window and its timers stay.
    /// https://html.spec.whatwg.org/multipage/dynamic-markup-insertion.html#document-open-steps
    pub(super) fn replace_document(&mut self) -> Result<(), String> {
        self.state.rebuild(self.doc)?;
        self.state.work(self.doc.nodes.len())?;
        let roots = self.doc.nodes[0].children.clone();
        let mut leaving = Vec::new();
        for &root in &roots { leaving.extend(self.departing_subtree(root, true)?); }
        // What the old parser has not reached never comes into the document.
        let parsing = self.state.startup.is_some() || self.state.writing.rest.is_some();
        let unparsed: Vec<usize> = (1..self.doc.nodes.len())
            .filter(|&node| parsing && self.doc.nodes.parent(node).is_none() && !self.state.detached_nodes.contains(&node) && !roots.contains(&node)).collect();
        let sheets = self.prepare_style_transfers(&[], &leaving, true)?;
        let form_plan = self.prepare_select_form_change(None, &roots.iter().map(|&root| (root, None)).collect::<Vec<_>>())?;
        self.state.prepare_range_changes(1, leaving.len())?;
        let followers = self.prepare_followers(&forms::ContentChange { nodes: &leaving, leaving: leaving.len(), parent: Some(0), ..Default::default() })?;
        let parser = Box::new(crate::html::LiveParser::open(self.state.node_limit)?);
        let targets: HashSet<u32> = leaving.iter().map(|&node| node_handle(node)).chain([DOCUMENT, WINDOW]).collect();
        self.state.retain_listeners(|listener| !targets.contains(&listener.target))?;

        parser.take_document(self.doc);
        self.state.ranges_remove(0, 0, roots.len(), &leaving);
        self.doc.nodes.clear_children(0);
        for &node in &leaving { self.state.detached_nodes.insert(node); }
        form_plan.commit(self.forms);
        self.commit_inline_sheet_batch(sheets);
        self.commit_departure(&leaving);
        self.commit_followers(followers, &leaving);
        self.commit_departure(&unparsed);
        for node in &unparsed { self.forms.controls.remove(node); }
        self.state.retained = self.state.retained.saturating_sub(self.doc.title.capacity());
        self.doc.title = String::new();
        self.state.restart_parsing(parser, unparsed);
        if !roots.is_empty() {
            let removed = roots.into_iter().map(node_handle).collect();
            self.state.writing.emptied_tree(NativeChildListChange { target: DOCUMENT, added: Vec::new(), removed, previous: None, next: None });
        }
        self.state.dom_committed();
        self.state.dirty = true;
        self.state.layout_changed();
        Ok(())
    }

    /// Runs after the nodes have left. Nothing here can fail.
    pub(super) fn commit_departure(&mut self, nodes: &[usize]) {
        if nodes.iter().any(|&node| self.live_blank_frame(node)) { self.commit_blank_frames(nodes, Vec::new()); }
        for &node in nodes {
            if self.dom_stylesheet(node) { self.retire_stylesheet(node); }
        }
    }

    /// Replaces content of any kind with one text, or with nothing.
    pub(super) fn replace_content_with_text(&mut self, node: usize, text: DomString) -> Result<(), String> {
        // Refuse before the new nodes exist.
        if self.doc.nodes[node].namespace == crate::html::Namespace::UnknownForeign {
            return Err("Text replacement requires a known namespace; no tree was changed.".into());
        }
        let caption = self.caption_owner_at(Some(node))?;
        self.checked_replacement_ancestors(node, false, caption)?;
        for child in self.doc.nodes[node].children.clone() { self.leaving_subtree(child)?; }
        self.check_node_limit(2)?;
        // Observers expect the text to be the first new node.
        let text = if text.is_empty() { None } else { Some(self.create_dom_node(NodeKind::Text(text))?) };
        let Value::Host(fragment) = self.create_dom_node(NodeKind::DocumentFragment)? else { unreachable!("a new node has a handle") };
        if let Some(text) = text {
            let place = self.dom_node(fragment)?;
            self.mutate_dom_tree(place, "appendChild", &[text])?;
        }
        self.parent_replace_all(node_handle(node), &[Value::Host(fragment)])?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "script_content_removal_tests.rs"]
mod tests;
