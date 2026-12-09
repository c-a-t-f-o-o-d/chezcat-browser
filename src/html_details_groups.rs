//! Initial membership of named HTML details in the parsed main document.
use super::*;

impl Document {
    pub(super) fn enforce_initial_details_groups(
        &mut self, scripting: bool, check_cancel: &dyn Fn() -> Result<(), String>,
    ) -> Result<(), String> {
        let candidates = self.initial_named_disclosures(scripting, check_cancel)?;
        let mut closed = Vec::new();
        {
            let mut open_names = HashSet::new();
            for node in candidates {
                check_cancel()?;
                let name = self.dom_attr(node, "name").unwrap().scalar()?;
                if open_names.contains(name) {
                    closed.try_reserve(1).map_err(|_| "Cannot reserve initially closed details.")?;
                    closed.push(node);
                } else {
                    open_names.try_reserve(1).map_err(|_| "Cannot reserve parsed details name groups.")?;
                    open_names.insert(name);
                }
            }
        }
        check_cancel()?;
        for &node in &closed {
            let NodeKind::Element { attrs, .. } = &mut self.nodes[node].kind else { unreachable!() };
            attrs.retain(|attr| !attr.name.html_is("open"));
        }
        if scripting {
            self.initial_details_closed = closed;
        }
        Ok(())
    }

    fn initial_named_disclosures(
        &self, scripting: bool, check_cancel: &dyn Fn() -> Result<(), String>,
    ) -> Result<Vec<usize>, String> {
        let mut candidates = Vec::new();
        let mut branches = Vec::new();
        branches.try_reserve(1).map_err(|_| "Cannot reserve parsed details traversal.")?;
        branches.push(self.nodes[0].children.iter());
        let mut visited = 0;
        while let Some(children) = branches.last_mut() {
            let Some(&node) = children.next() else {
                branches.pop();
                continue;
            };
            visited += 1;
            if visited % 256 == 0 {
                check_cancel()?;
            }
            let entry = &self.nodes[node];
            let NodeKind::Element { tag, .. } = &entry.kind else { continue };
            if inert_dom_tag(tag, scripting) {
                continue;
            }
            if self.is_details(node) && self.dom_attr(node, "open").is_some()
                && self.dom_attr(node, "name").is_some_and(|name| !name.is_empty())
            {
                candidates.try_reserve(1).map_err(|_| "Cannot reserve parsed named disclosures.")?;
                candidates.push(node);
            }
            if !entry.children.is_empty() {
                branches.try_reserve(1).map_err(|_| "Cannot reserve parsed details traversal.")?;
                branches.push(entry.children.iter());
            }
        }
        // Foster parenting and formatting recovery may change tree position.
        // Full-document parsing retains identity in original insertion order.
        candidates.sort_unstable();
        check_cancel()?;
        Ok(candidates)
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parsed_details_groups_use_distinct_names_and_exclude_template_contents() {
        let doc = parse_loaded_document_with_scripting(r#"
            <!doctype html>
            <template><details id=quiet name=g open></details></template>
            <details id=first name=g open></details><details id=second name=g open></details>
            <details id=case name=G open></details><details id=empty1 name="" open></details>
            <details id=empty2 name="" open></details>
        "#, false, &|| Ok(())).unwrap();
        let node = |id| (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(id)).unwrap();
        assert!(doc.is_closed_details(node("second")));
        for id in ["quiet", "first", "case", "empty1", "empty2"] {
            assert_eq!(doc.attr(node(id), "open"), Some(""), "{id}");
        }
        assert!(!doc.scripting_enabled && doc.initial_details_closed.is_empty());
    }

    #[test]
    fn parsed_details_groups_keep_insertion_order_when_a_table_fosters_later_content() {
        let doc = parse_loaded_document_with_scripting(r#"
            <!doctype html><table id=t><tr><td><details id=first name=g open></details></td></tr>
            <details id=second name=g open></details></table>
        "#, true, &|| Ok(())).unwrap();
        let node = |id| (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(id)).unwrap();
        let (first, second, table) = (node("first"), node("second"), node("t"));
        let siblings = doc.nodes.iter().find(|entry| entry.children.contains(&table)).unwrap();
        let position = |node| siblings.children.iter().position(|&child| child == node).unwrap();
        assert!(position(second) < position(table));
        assert!(!doc.is_closed_details(first));
        assert!(doc.is_closed_details(second));
        assert_eq!(doc.initial_details_closed, vec![second]);
    }
}
