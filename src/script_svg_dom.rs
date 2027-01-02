//! Namespace-preserving passive SVG edges and shared transfer admission.
use super::*;

pub(super) use crate::html::foreign_data;

/// Whether an element of another namespace can come from another document. A
/// script cannot: whether it may still run is not known here.
pub(super) fn movable_foreign(node: &Node) -> bool {
    foreign_data(node) && crate::html::resource_name(node) != "script"
}

/// The name that decides how a change of the tree treats an element. The title
/// of a drawing is ordinary text, unlike the title of the page.
pub(super) fn change_name(doc: &Document, node: usize) -> &str {
    let name = tag(doc, node);
    if name == "title" && doc.nodes[node].namespace != crate::html::Namespace::Html { "" } else { name }
}

impl Bridge<'_> {
    pub(super) fn validate_svg_node(&mut self, node: usize) -> Result<(), String> {
        let item = &self.doc.nodes[node];
        if item.namespace != crate::html::Namespace::Svg {
            return Ok(());
        }
        let work = if let NodeKind::Element { attrs, .. } = &item.kind {
            attrs.iter().fold(attrs.len() + 1, |n, a| {
                n.saturating_add(a.name.bytes())
                    .saturating_add(a.value.len())
            })
        } else {
            1
        };
        self.state.work(work)?;
        if !crate::html::svg_dom_transfer(&self.doc.nodes[node]) {
            // Unsupported graphics are inert data. They stay unpainted wherever
            // they go.
            return Ok(());
        }
        if let NodeKind::Element { attrs, .. } = &self.doc.nodes[node].kind {
            for attr in attrs {
                if attr.name.html_is("style") {
                    validate_style(&attr.value, self.state.limits.host.string_bytes)?;
                }
            }
        }
        Ok(())
    }
}
