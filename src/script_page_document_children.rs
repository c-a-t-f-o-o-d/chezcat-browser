//! The children of the page's own document, as parent of a tree change.
//! https://dom.spec.whatwg.org/#concept-node-ensure-pre-insertion-validity
use super::*;

impl Bridge<'_> {
    /// The node whose child list a change of this object concerns. The page's
    /// document is the first node, which has no handle of its own.
    pub(super) fn changed_parent(&self, object: u32) -> Option<usize> {
        if object == DOCUMENT || object == node_handle(0) { return Some(0); }
        node_index(object).filter(|&node| self.dom_accessible(node))
    }

    pub(super) fn validate_page_children(&self, method: &str, args: &[Value]) -> Result<(), (&'static str, String)> {
        let node = |at: usize| match args.get(at) {
            Some(Value::Host(handle)) if self.namespace_receiver(*handle) => Ok(*handle),
            _ => Err(("TypeError", format!("{method} requires a Node."))),
        };
        let incoming = node(0)?;
        let reference = match args.get(1) {
            _ if !matches!(method, "insertBefore" | "replaceChild") => None,
            Some(Value::Null | Value::Undefined) if method == "insertBefore" => None,
            _ => Some(node(1)?),
        };
        let held = |handle| node_index(handle).is_some_and(|child| self.doc.nodes.parent(child) == Some(0));
        if method == "removeChild" {
            return if held(incoming) { Ok(()) } else { Err(("NotFoundError", "The node is not a child of the document.".into())) };
        }
        if incoming == DOCUMENT {
            return Err(("HierarchyRequestError", "Insertion would create a DOM cycle.".into()));
        }
        if reference.is_some_and(|child| !held(child)) {
            return Err(("NotFoundError", "The reference node is not a child of the document.".into()));
        }
        self.validate_document_children(DOCUMENT, method, args)?;
        let kind = self.inert_node_type(incoming);
        if method != "replaceChild" {
            if let Some(template) = self.checked_inert_fragment(incoming) {
                return self.validate_inert_fragment_insertion(DOCUMENT, template, method, args);
            }
            if kind.is_some() { return self.validate_inert_direct_insertion(DOCUMENT, incoming, method, args); }
        }
        if node_index(incoming).is_none() || kind.is_some() {
            return Err(("NotSupportedError", "Inserting a node of this document into the page's document is not implemented.".into()));
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "script_page_document_children_tests.rs"]
mod tests;
