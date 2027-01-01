//! Markup that scripts set in XML documents and in documents without a window.
use super::*;
use crate::dom_string::DomStringRef;
use crate::html::{element_names::{self, NamespaceRef}, xml, DocumentKind, FragmentContext};
use std::collections::BTreeMap;

const XMLNS: &str = "http://www.w3.org/2000/xmlns/";

/// The text of a name. Those with an unpaired surrogate have none.
fn text(name: DomStringRef<'_>) -> Result<Option<String>, String> {
    if let DomStringRef::Scalar(name) = name { script_clone_node::copy_text(name).map(Some) } else { Ok(None) }
}

impl Bridge<'_> {
    /// The name of an element and the namespaces in scope on it. Without an
    /// element, the content is that of an HTML body.
    /// https://html.spec.whatwg.org/multipage/xhtml.html#parsing-xhtml-fragments
    fn xml_context(&mut self, element: Option<u32>) -> Result<Option<xml::Context>, String> {
        let Some(element) = element else {
            return Ok(Some(xml::Context { name: "body".into(), bindings: vec![(None, HTML_NAMESPACE.into())] }));
        };
        // The nearest one counts, as for lookupNamespaceURI(). It can also say
        // that a prefix has no namespace.
        let mut found = BTreeMap::<Option<String>, Option<String>>::new();
        let mut next = Some(element);
        while let Some(at) = next {
            let (_, _, attrs) = self.namespace_facts(at)?;
            let bytes = attrs.iter().fold(attrs.len() + 1, |bytes, attr| bytes.saturating_add(attr.name.bytes()).saturating_add(attr.value.logical_bytes()));
            self.state.work(bytes)?;
            self.state.copies(bytes)?;
            let (class, names, attrs) = self.namespace_facts(at)?;
            let prefix = element_names::prefix(class, names)?.map(DomString::view);
            let own = match element_names::namespace(class, names)? {
                NamespaceRef::Null => None,
                NamespaceRef::Static(uri) => Some((prefix, DomStringRef::Scalar(uri))),
                NamespaceRef::Owned(uri) => Some((prefix, uri.view())),
            };
            let declared = attrs.iter().filter(|attr| attr.name.namespace_uri().is_some_and(|uri| *uri == XMLNS))
                .map(|attr| (attr.name.prefix().map(|_| attr.name.local().view()), attr.value.view()));
            for (prefix, uri) in own.into_iter().chain(declared) {
                // No name or address of XML has an unpaired surrogate.
                let Some(prefix) = prefix.map_or(Ok(Some(None)), |prefix| text(prefix).map(|prefix| prefix.map(Some)))? else { return Ok(None) };
                if matches!(prefix.as_deref(), Some("xml" | "xmlns")) || found.contains_key(&prefix) { continue; }
                let Some(uri) = text(uri)? else { return Ok(None) };
                found.insert(prefix, Some(uri).filter(|uri| !uri.is_empty()));
            }
            next = self.namespace_parent_element(at);
        }
        let (class, tag, names) = self.element_name_parts(element)?;
        let Some(mut name) = text(element_names::local(class, tag, names)?)? else { return Ok(None) };
        if let Some(prefix) = element_names::prefix(class, names)? {
            let Some(prefix) = text(prefix.view())? else { return Ok(None) };
            name = format!("{prefix}:{name}");
        }
        Ok(Some(xml::Context { name, bindings: found.into_iter().filter_map(|(prefix, uri)| Some((prefix, uri?))).collect() }))
    }

    /// Parses the content of an element of an XML document. An error in it is
    /// a SyntaxError.
    pub(in crate::scripting) fn parse_xml_fragment(&mut self, element: Option<u32>, source: DomStringRef<'_>) -> Result<Document, String> {
        let bytes = source.logical_bytes();
        if bytes > self.state.limits.host.string_bytes { return Err("XML fragment source exceeds the host string limit.".into()); }
        let context = self.xml_context(element)?;
        let (Some(context), DomStringRef::Scalar(source)) = (context, source) else {
            return Err(self.state.exception("SyntaxError", "The markup or its context contains a character that is not allowed in XML.".into()));
        };
        let (limit, state) = (self.inert_remaining_entries_with_release(0), &mut *self.state);
        match xml::parse_fragment(source, &context, limit, &mut |units| { state.work(units)?; state.copies(units) }) {
            Ok(parsed) => { self.validate_inner_html_text(&parsed)?; Ok(parsed) }
            Err(xml::Failure::Malformed(problem)) => Err(self.state.exception("SyntaxError", format!("The markup is not well-formed XML: {problem}"))),
            Err(xml::Failure::Stopped(message)) => Err(message),
        }
    }

    /// Parses the content of an element that is not in the tree of the page,
    /// in the language of its document. Scripts do not run there.
    pub(in crate::scripting) fn parse_inert_markup(&mut self, element: u32, source: DomStringRef<'_>) -> Result<Document, String> {
        if self.xml_markup(element) { return self.parse_xml_fragment(Some(element), source); }
        self.parse_markup_in(element, source, false)
    }

    /// Parses HTML for an element, in the mode of its document.
    pub(in crate::scripting) fn parse_markup_in(&mut self, element: u32, source: DomStringRef<'_>, scripting: bool) -> Result<Document, String> {
        let mut in_form = false;
        let mut next = Some(element);
        while let Some(at) = next {
            self.state.work(1)?;
            let (class, tag, _) = self.element_name_parts(at)?;
            if class == crate::html::Namespace::Html && tag == "form" { in_form = true; break; }
            next = self.namespace_parent_element(at);
        }
        let mode = self.inert_document_mode_for_node(element).unwrap_or(self.doc.mode);
        let available = self.charge_markup(source)?;
        let node = xml_markup::held(self.doc, self.state, element)?;
        let NodeKind::Element { tag, attrs, .. } = &node.kind else { return Err("Markup needs an element around it.".into()) };
        let encoding = attrs.iter().find(|attr| attr.name.html_is("encoding")).map(|attr| attr.value.as_str());
        let parsed = crate::html::parse_contextual_markup(source, FragmentContext { name: tag, namespace: node.namespace, encoding, mode, in_form }, scripting, available)?;
        drop(node);
        self.validate_inner_html_text(&parsed)?;
        Ok(parsed)
    }

    /// Admits markup to the HTML parser. The result is the storage that is left.
    pub(in crate::scripting) fn charge_markup(&mut self, source: DomStringRef<'_>) -> Result<usize, String> {
        let bytes = source.logical_bytes();
        if bytes > self.state.limits.host.string_bytes { return Err("HTML fragment source exceeds the host string limit.".into()); }
        // Text of raw characters needs at most twelve bytes for each of them.
        let scratch = if matches!(source, DomStringRef::Raw(_)) { bytes.saturating_mul(6) } else { bytes.saturating_mul(2) };
        self.state.work(scratch)?;
        self.state.copies(scratch)?;
        Ok(self.state.retained_limit.saturating_sub(self.state.retained))
    }

    pub(in crate::scripting) fn set_inert_html(&mut self, element: u32, source: DomStringRef<'_>) -> Result<(), String> {
        let parsed = self.parse_inert_markup(element, source)?;
        self.replace_inert_children(element, parsed)
    }

    /// A new fragment with markup that is parsed for a place in a document
    /// without a window, or in an XML page.
    /// https://html.spec.whatwg.org/multipage/dynamic-markup-insertion.html#dom-range-createcontextualfragment
    pub(in crate::scripting) fn contextual_fragment(&mut self, place: u32, source: DomStringRef<'_>) -> Result<Value, String> {
        let element = match self.tree_walker_node_type(place) {
            Some(1) => Some(place),
            Some(3 | 4 | 8) => self.namespace_parent_element(place),
            _ => None,
        };
        if self.inert_node_type(place).is_none() {
            let parsed = self.parse_xml_fragment(element, source)?;
            return self.publish_contextual_html_fragment(parsed);
        }
        let owner = if self.inert_document(place) { place } else { self.state.inert_documents.node(place).ok_or("The place of the markup is unavailable.")?.owner };
        let xml = match self.state.inert_documents.node(owner).map(|node| &node.kind) {
            Some(Kind::Document(document)) => document.kind == DocumentKind::Xml,
            Some(Kind::TemplateDocument { kind, .. }) => *kind == DocumentKind::Xml,
            _ => self.doc.kind == DocumentKind::Xml,
        };
        let parsed = if xml {
            self.parse_xml_fragment(element, source)?
        } else {
            // The root element of HTML stands for its body.
            let element = match element {
                Some(element) => { let (class, tag, _) = self.element_name_parts(element)?; Some(element).filter(|_| class != crate::html::Namespace::Html || tag != "html") }
                None => None,
            };
            match (element, source) {
                (Some(element), source) => self.parse_inert_markup(element, source)?,
                (None, source) => {
                    let mode = self.inert_document_mode_for_node(owner).unwrap_or(crate::html::DocumentMode::NoQuirks);
                    let available = self.charge_markup(source)?;
                    let parsed = crate::html::parse_contextual_markup(source, FragmentContext { mode, ..FragmentContext::html("body") }, false, available)?;
                    self.validate_inner_html_text(&parsed)?;
                    parsed
                }
            }
        };
        let Value::Host(fragment) = self.inert_create_node(owner, "createDocumentFragment", &[])? else { unreachable!("a factory returns a node") };
        self.replace_inert_children(fragment, parsed)?;
        Ok(Value::Host(fragment))
    }
}

#[cfg(test)]
#[path = "script_xml_fragments_tests.rs"]
mod tests;
