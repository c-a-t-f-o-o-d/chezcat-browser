//! What happens to scripts, resources, controls and titles that leave a tree.
use super::*;

/// The title that the page has once the nodes have left.
pub(super) struct Departure { title: Option<String> }

impl Bridge<'_> {
    /// The nodes that leave a tree together with `root`. A script that has
    /// started goes on, and one that has not started yet still runs.
    /// https://dom.spec.whatwg.org/#concept-node-remove
    pub(super) fn leaving_subtree(&mut self, root: usize) -> Result<Vec<usize>, String> {
        let (mut nodes, mut stack) = (Vec::new(), vec![root]);
        while let Some(node) = stack.pop() {
            self.state.work(1)?;
            if !self.doc.nodes[node].children.is_empty() { self.own_template_children(node)?; }
            // These own a page, a player or the addresses of the document.
            let stays = self.doc.nodes[node].namespace == crate::html::Namespace::Html && match tag(self.doc, node) {
                "html" | "head" | "body" | "base" | "audio" => true,
                "video" => !self.inert_created_video(node),
                "iframe" => !self.live_blank_frame(node) && self.validate_blank_frame(node).is_err(),
                _ => false,
            };
            if stays {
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

    /// The last step that can fail before the nodes leave.
    pub(super) fn admit_departure(&mut self, nodes: &[usize]) -> Result<Departure, String> {
        self.state.work(nodes.len())?;
        if !nodes.iter().any(|&node| tag(self.doc, node) == "title") { return Ok(Departure { title: None }); }
        let Some(current) = self.state.title_element(self.doc)?.filter(|title| nodes.contains(title)) else { return Ok(Departure { title: None }) };
        self.state.work(nodes.len())?;
        self.state.copies(nodes.len().saturating_mul(size_of::<usize>()))?;
        let leaving: HashSet<usize> = nodes.iter().copied().collect();
        // The first title element of the document counts, so the next one is
        // after it. In a drawing it is a child of the root element.
        let drawing = self.doc.drawing();
        let mut next = self.doc.next_active(current);
        while let Some(node) = next {
            self.state.work(1)?;
            let title = tag(self.doc, node) == "title" && match drawing {
                Some(root) => self.doc.nodes.parent(node) == Some(root) && self.doc.nodes[node].namespace == crate::html::Namespace::Svg,
                None => self.doc.nodes[node].namespace == crate::html::Namespace::Html,
            };
            if title && !leaving.contains(&node) { break; }
            next = self.doc.next_active(node);
        }
        let title = match next {
            Some(node) => self.title_child_text(node_handle(node), true)?.into_parts().0,
            None => String::new(),
        };
        let old = self.doc.title.capacity().min(self.state.retained);
        self.state.replace_storage(old, title.capacity(), 0)?;
        Ok(Departure { title: Some(title) })
    }

    /// Runs after the nodes have left. Nothing here can fail.
    pub(super) fn commit_departure(&mut self, nodes: &[usize], departure: Departure) {
        if nodes.iter().any(|&node| self.live_blank_frame(node)) { self.commit_blank_frames(nodes, Vec::new()); }
        for &node in nodes {
            if self.dom_stylesheet(node) { self.retire_stylesheet(node); }
        }
        if let Some(title) = departure.title { self.doc.title = title; }
    }

    /// Replaces content of any kind with one text, or with nothing.
    pub(super) fn replace_content_with_text(&mut self, node: usize, text: DomString) -> Result<(), String> {
        // Refuse before the new nodes exist.
        if self.doc.nodes[node].namespace == crate::html::Namespace::UnknownForeign {
            return Err("Text replacement requires a known namespace; no tree was changed.".into());
        }
        if matches!(tag(self.doc, node), "script" | "style" | "link" | "iframe" | "select" | "option" | "optgroup") {
            return Err("Replacing the native control or resource content of this element is not implemented; no tree was changed.".into());
        }
        let caption = self.caption_owner_at(Some(node))?;
        self.checked_replacement_ancestors(node, false, None, caption)?;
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
