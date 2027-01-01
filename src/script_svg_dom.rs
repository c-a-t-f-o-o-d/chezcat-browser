//! Namespace-preserving passive SVG edges and shared transfer admission.
use super::*;

pub(super) use crate::html::foreign_data;

/// The name that decides how a change of the tree treats an element. The title
/// of a drawing is ordinary text, unlike the title of the page.
pub(super) fn change_name(doc: &Document, node: usize) -> &str {
    let name = tag(doc, node);
    if name == "title" && doc.nodes[node].namespace != crate::html::Namespace::Html { "" } else { name }
}

impl Bridge<'_> {
    fn svg_node_facts(&self, object: u32) -> Option<(crate::html::Namespace, &str)> {
        let node = if let Some(source) = self.inert_import_source(object) {
            match source {
                script_inert_documents::ImportSource::Parsed { node, .. } => node,
                script_inert_documents::ImportSource::Element(tag) => return Some((crate::html::Namespace::Html, tag)),
                _ => return Some((crate::html::Namespace::None, "")),
            }
        } else {
            self.doc.nodes.get(node_index(object)?)?
        };
        Some(match &node.kind {
            NodeKind::Element { tag, .. } => (node.namespace, tag.as_str()),
            _ => (crate::html::Namespace::None, ""),
        })
    }
    pub(super) fn validate_svg_edge(&mut self, parent: u32, child: u32) -> Result<(), String> {
        self.state.work(1)?;self.validate_svg_activation_edge(parent,child)
    }
    pub(super) fn validate_svg_activation_edge(&self,parent:u32,child:u32)->Result<(),String>{
        // A document has children of every namespace.
        if self.changed_parent(parent) == Some(0) { return Ok(()); }
        let (pns, _) = self
            .svg_node_facts(parent)
            .ok_or("SVG parent identity is unavailable.")?;
        let (cns, ctag) = self
            .svg_node_facts(child)
            .ok_or("SVG child identity is unavailable.")?;
        // Like the page parser, an SVG element accepts any child. What has no
        // drawing support is ordinary data and stays unpainted.
        let unpainted = cns == crate::html::Namespace::Svg && !crate::html::svg_dom_name(ctag);
        if unpainted || matches!(pns, crate::html::Namespace::Svg | crate::html::Namespace::Other) { return Ok(()); }
        if cns == crate::html::Namespace::Svg {
            let fragment =
                self.fragment_receiver(parent) || self.inert_node_type(parent) == Some(11);
            if !fragment && (pns != crate::html::Namespace::Html || ctag != "svg") {
                return Err("Only a real SVG root may enter ordinary HTML flow; SVG fragments remain data until wrapped.".into());
            }
        }
        Ok(())
    }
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
            // they go, so only active content prevents moving them.
            let NodeKind::Element { tag, .. } = &self.doc.nodes[node].kind else { return Ok(()); };
            if tag != "script" { return Ok(()); }
            return Err("SVG transfer requires supported passive namespace/attributes and local references.".into());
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
