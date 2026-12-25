//! What happens to scripts, resources and controls that leave a tree, and what
//! follows the elements that name or play something for the whole page.
use super::*;

/// What can change with nodes that move, enter or leave.
pub(super) struct Followers {
    /// The base element in charge before the change, if a base is involved.
    base: Option<Option<usize>>,
    /// The texts of all titles that the page can have after the change.
    titles: Option<Vec<(usize, String)>>,
    /// The style elements whose text changes.
    styles: Vec<usize>,
    /// The page's player is among the nodes and was in the document.
    video: bool,
}

impl Bridge<'_> {
    /// The nodes that leave a tree together with `root`. A script that has
    /// started goes on, and one that has not started yet still runs.
    /// https://dom.spec.whatwg.org/#concept-node-remove
    pub(super) fn leaving_subtree(&mut self, root: usize) -> Result<Vec<usize>, String> {
        let (mut nodes, mut stack) = (Vec::new(), vec![root]);
        while let Some(node) = stack.pop() {
            self.state.work(1)?;
            if !self.doc.nodes[node].children.is_empty() { self.own_template_children(node)?; }
            // The page cannot do without its root.
            if self.doc.nodes[node].namespace == crate::html::Namespace::Html && tag(self.doc, node) == "html" {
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

    /// Runs before a change of the tree with the nodes that move and the parent
    /// that they get or that gets new children. This is the last step for
    /// elements that count for the whole page that can fail.
    pub(super) fn prepare_followers(&mut self, nodes: &[usize], parent: Option<usize>) -> Result<Followers, String> {
        self.state.work(nodes.len())?;
        let base = if nodes.iter().any(|&node| self.doc.base_address(node).is_some()) { Some(self.prepare_base_change()?) } else { None };
        let titles = if nodes.iter().any(|&node| self.names_page(node)) { Some(self.possible_titles(nodes)?) } else { None };
        let video = self.state.embedded_video.as_ref().is_some_and(|video| self.doc.nodes.connected(video.node) && nodes.contains(&video.node));
        let styles = self.prepare_style_updates(nodes, parent)?;
        Ok(Followers { base, titles, styles, video })
    }

    /// Runs after the change. Nothing here can fail.
    pub(super) fn commit_followers(&mut self, followers: Followers, nodes: &[usize]) {
        if let Some(old) = followers.base { self.commit_base_change(old, nodes); }
        if let Some(mut titles) = followers.titles {
            let current = self.doc.title_element(&mut |_| Ok(())).unwrap_or(None);
            let title = titles.iter().position(|(node, _)| Some(*node) == current).map_or_else(String::new, |at| titles.swap_remove(at).1);
            self.state.retained = self.state.retained.saturating_sub(self.doc.title.capacity()) + title.capacity();
            self.doc.title = title;
        }
        self.commit_style_updates(followers.styles);
        if followers.video { self.bound_video_left(); }
    }

    /// A title of the kind that names this document, wherever it is.
    fn names_page(&self, node: usize) -> bool {
        tag(self.doc, node) == "title" && self.doc.nodes[node].namespace
            == if self.doc.drawing().is_some() { crate::html::Namespace::Svg } else { crate::html::Namespace::Html }
    }

    fn possible_titles(&mut self, nodes: &[usize]) -> Result<Vec<(usize, String)>, String> {
        // One walk here and one after the change.
        self.state.work(self.doc.nodes.len().saturating_mul(2))?;
        let mut found: Vec<usize> = nodes.iter().copied().filter(|&node| self.names_page(node)).collect();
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
        let (mut titles, mut bytes) = (Vec::new(), 0usize);
        titles.try_reserve_exact(found.len()).map_err(|_| "Cannot reserve the titles.")?;
        for node in found {
            let title = self.title_child_text(node_handle(node), true)?.into_parts().0;
            bytes = bytes.saturating_add(title.capacity());
            titles.push((node, title));
        }
        if self.state.retained.saturating_add(bytes) > self.state.retained_limit { return Err("Title storage allowance exhausted.".into()); }
        Ok(titles)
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
        if matches!(tag(self.doc, node), "link" | "iframe" | "select" | "option" | "optgroup") {
            return Err("Replacing the native control or resource content of this element is not implemented; no tree was changed.".into());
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
