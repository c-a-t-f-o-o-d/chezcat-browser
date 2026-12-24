//! A small HTML subset parser. It builds an arena of nodes without recursion.
//!
//! Tree construction and foreign content remain partial. Named character
//! references use the complete pinned normative table. Numeric references,
//! legacy matching, and attribute ambiguity follow
//! https://html.spec.whatwg.org/multipage/parsing.html#character-reference-state
//! An unfinished tag consumes the rest of the input. Loaded documents report
//! tree capacity exhaustion before commit. Small internal parses keep a prefix.

use std::borrow::Cow;
use std::collections::HashSet;
use crate::dom_string::DomString;

#[path = "html_named_references.rs"]
mod named_references;
#[path = "html_script_data.rs"]
mod script_data;
#[path = "html_data_characters.rs"]
mod data_characters;
#[path = "html_tag_tokens.rs"]
mod tag_tokens;

#[cfg(test)]
#[path = "html_script_data_tests.rs"]
mod script_data_tests;

#[cfg(test)]
#[path = "html_script_end_tag_tests.rs"]
mod script_end_tag_tests;

#[cfg(test)]
#[path = "html_tag_token_tests.rs"]
mod tag_token_tests;

#[cfg(test)]
#[path = "html_fragment_token_guard_tests.rs"]
pub(crate) mod fragment_token_guard_tests;

#[cfg(test)]
#[path = "html_text_state_boundary_tests.rs"]
mod text_state_boundary_tests;

#[cfg(test)]
#[path = "html_data_character_tests.rs"]
mod data_character_tests;

#[cfg(test)]
#[path = "html_head_noscript_tests.rs"]
mod head_noscript_tests;

#[cfg(test)]
#[path = "html_named_reference_tests.rs"]
mod named_reference_tests;

#[cfg(test)]
#[path = "html_button_start_tests.rs"]
mod button_start_tests;

#[cfg(test)]
#[path = "html_fragment_legacy_void_tests.rs"]
mod fragment_legacy_void_tests;

#[cfg(test)]
#[path = "html_pre_listing_tests.rs"]
mod pre_listing_tests;

#[cfg(test)]
#[path = "html_xmp_start_tests.rs"]
mod xmp_start_tests;

#[cfg(test)]
#[path = "html_ruby_start_tests.rs"]
mod ruby_start_tests;

#[cfg(test)]
#[path = "html_foundation_adapter_tests.rs"]
mod foundation_adapter;

#[cfg(test)]
#[path = "html_foreign_content_tests.rs"]
mod foreign_content_tests;

#[path = "html_foreign_content.rs"]
mod foreign_content;
#[path = "html_svg_namespace.rs"]
mod svg_namespace;
#[path="html_doctype.rs"]
mod doctype;
#[path="html_document_structure.rs"]
mod document_structure;
#[path = "html_template_initial.rs"]
mod template_initial;
#[path = "html_details_groups.rs"]
mod details_groups;
#[path="html_table_construction.rs"]
mod table_construction;
#[path="html_active_formatting.rs"]
mod active_formatting;
#[path="html_processing_instructions.rs"]
mod processing_instructions;
#[path="html_document_mode.rs"]
mod document_mode;
#[path="html_element_names.rs"]
pub(crate) mod element_names;
pub(crate) use element_names::{ExpandedElementName,ElementNamespaceValue};

const MAX_NODES: usize = 20_000;
pub(crate) const MAX_LOADED_DOCUMENT_NODES: usize = 262_144;
const MAX_DEPTH: usize = 128; // Open-element stack, including the synthetic root.

/// A host-only node identity. Vec indices cannot reach usize::MAX, which
/// represents no target. Atomic storage preserves Document's Sync use.
#[derive(Debug)]
pub(crate) struct NativeNode(std::sync::atomic::AtomicUsize);
impl Default for NativeNode{fn default()->Self{Self(std::sync::atomic::AtomicUsize::new(usize::MAX))}}
impl NativeNode{
    pub(crate) fn get(&self)->Option<usize>{let node=self.0.load(std::sync::atomic::Ordering::Relaxed);(node!=usize::MAX).then_some(node)}
    pub(crate) fn set(&self,node:Option<usize>){self.0.store(node.unwrap_or(usize::MAX),std::sync::atomic::Ordering::Relaxed);}
}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(crate) enum DocumentKind {Html,Xml}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(crate) enum DocumentMode {NoQuirks,LimitedQuirks,Quirks}
impl DocumentMode {
    pub(crate) fn compat_mode(self)->&'static str{if self==Self::Quirks{"BackCompat"}else{"CSS1Compat"}}
}
#[derive(Debug)]
pub(crate) struct DocumentTypeData {
    pub(crate) name:DomString,
    pub(crate) public_id:DomString,
    pub(crate) system_id:DomString,
}
impl DocumentTypeData {
    pub(crate) fn html()->Result<Self,String>{let mut name=String::new();name.try_reserve_exact(4).map_err(|_|"Cannot reserve HTML doctype name.")?;name.push_str("html");Ok(Self{name:name.into(),public_id:DomString::new(),system_id:DomString::new()})}
    pub(crate) fn capacity(&self)->usize{self.name.capacity()+self.public_id.capacity()+self.system_id.capacity()}
    pub(crate) fn used_bytes(&self)->usize{self.name.used_bytes()+self.public_id.used_bytes()+self.system_id.used_bytes()}
    pub(crate) fn try_clone(&self)->Result<Self,String>{Ok(Self{name:self.name.try_clone()?,public_id:self.public_id.try_clone()?,system_id:self.system_id.try_clone()?})}
}

#[derive(Debug)]
pub(crate) struct ParserScriptFailure {
    pub(crate) node: usize,
    pub(crate) delivery: ParserScriptFailureDelivery,
    pub(crate) meta_referrer_policy: Option<MetaReferrerPolicy>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MetaReferrerPolicy {
    Parsed { node: usize, policy: crate::http::script_referrer::Policy },
    Changed(crate::http::script_referrer::Policy),
}

impl MetaReferrerPolicy {
    pub(crate) fn policy(self) -> crate::http::script_referrer::Policy {
        match self {
            Self::Parsed { policy, .. } | Self::Changed(policy) => policy,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum ParserScriptFailureDelivery {
    /// The number of executable startup sources already retained at failure.
    Acquisition { before_source: usize },
    PreparationTask,
}

#[derive(Debug)]
pub struct Document {
    pub(crate) kind:DocumentKind,
    pub(crate) mode:DocumentMode,
    /// Host-owned resource policy, never exposed as a document capability.
    pub stylesheet_limits: crate::css::StylesheetLimits,
    /// Host-only screen context; page script cannot supply viewport or input capabilities.
    pub media_environment: Option<crate::css::MediaEnvironment>,
    /// Host control focus; disconnected targets can be retired by native topology rebuilds.
    pub(crate) native_focus: NativeNode,
    pub(crate) native_hover: NativeNode,
    /// The element selected by fragment navigation for this document.
    pub(crate) fragment_target: NativeNode,
    /// One keyboard-navigation starting point established by fragment scrolling.
    pub(crate) fragment_focus_start: NativeNode,
    pub title: String,
    /// The committed resource's MIME essence. Synthetic text/image viewers
    /// retain the source type; plain parser callers create HTML documents.
    pub content_type: String,
    pub(crate) encoding: crate::text_codec::Encoding,
    /// Initial policy from the final committed document response.
    pub(crate) response_referrer_policy: Option<crate::http::script_referrer::Policy>,
    /// The loader delivers the end-of-parse value. Startup replays the preceding
    /// values at classic callback boundaries before installing that final value.
    pub(crate) meta_referrer_policy: Option<MetaReferrerPolicy>,
    pub nodes: Vec<Node>,
    /// Captured parser scripting setting. Enabled loaded HTML tokenizes native
    /// noscript as raw text; disabled and inert parses retain fallback markup.
    /// Execution still requires the separate resource and native authority gates.
    pub scripting_enabled: bool,
    /// Host-only results from the original loader, consumed once by startup.
    pub(crate) parser_script_failures: Vec<ParserScriptFailure>,
    /// Host-only async requests captured by the original parser load.
    pub(crate) parser_async_scripts: Option<crate::loader::ParserAsyncScripts>,
    // Parser-open details that became closed on admission to a name group.
    // Stored in arena order until the main document's initial task batch.
    pub(crate) initial_details_closed: Vec<usize>,
    /// CSP nonceability needs duplicate-attribute evidence even though normal
    /// HTML attribute lookup keeps only the first occurrence.
    pub nonce_unsafe_nodes: HashSet<usize>,
    /// Connected STYLE elements without an associated sheet after their type
    /// or content security policy was checked. Their text remains in the DOM.
    pub(crate) withheld_inline_styles: HashSet<usize>,
    /// Template hosts whose child list holds ordinary children. Without an entry
    /// the list still holds the parser's contents, which belong to another tree.
    pub(crate) ordinary_templates: HashSet<usize>,
    /// Host policy for rendering style attributes; script cannot alter it.
    pub(crate) style_policy: crate::csp::PolicySet,
    /// Direct CSSOM property writes are allowed by CSP, unlike attribute text.
    pub(crate) cssom_style_authorized: HashSet<usize>,
    /// Attribute writes after parse must see all installed meta policies.
    pub(crate) mutated_style_attributes: HashSet<usize>,
    pub(crate) pending_scroll_styles: crate::css::pending_scroll::Store,
}

#[derive(Clone, Copy)]
pub(crate) enum AncestorReveal {
    UntilFound(usize),
    Details(usize),
}

impl AncestorReveal {
    pub(crate) fn node(self) -> usize {
        match self {
            Self::UntilFound(node) | Self::Details(node) => node,
        }
    }
}

pub(crate) fn inert_dom_tag(name: &str, scripting: bool) -> bool {
    matches!(name, "script" | "style" | "template" | "iframe" | "object")
        || name == "noscript" && scripting
}

impl Document {
    pub(crate) fn is_template(&self, node: usize) -> bool {
        self.nodes.get(node).is_some_and(|entry| entry.namespace == Namespace::Html
            && matches!(&entry.kind, NodeKind::Element { tag, .. } if tag == "template"))
    }

    /// Parsed contents remain below their host until its first ordinary child
    /// change. They are never descendants of the host in the document tree.
    pub(crate) fn parked_template(&self, node: usize) -> bool {
        self.is_template(node) && !self.ordinary_templates.contains(&node)
    }

    /// Children in the DOM tree. A parsed host shows none of its contents.
    pub(crate) fn dom_children(&self, node: usize) -> &[usize] {
        if self.parked_template(node) { return &[]; }
        self.nodes.get(node).map_or(&[], |entry| entry.children.as_slice())
    }

    /// Whether the child list is outside the active document tree.
    pub(crate) fn inert_children(&self, node: usize) -> bool {
        matches!(self.nodes.get(node).map(|entry| &entry.kind), Some(NodeKind::Element { tag, .. })
            if inert_dom_tag(tag, self.scripting_enabled)) && !self.ordinary_templates.contains(&node)
    }

    /// HTML's body element is the first HTML body or frameset directly below
    /// the document's HTML root. Callers supply the known root element.
    pub(crate) fn body_element(&self, root: usize) -> Option<usize> {
        let element = self.nodes.get(root)?;
        if element.namespace != Namespace::Html
            || !matches!(&element.kind, NodeKind::Element { tag, .. } if tag == "html") {
            return None;
        }
        element.children.iter().copied().find(|&id| self.nodes.get(id).is_some_and(|child| {
            child.namespace == Namespace::Html
                && matches!(&child.kind, NodeKind::Element { tag, .. } if matches!(tag.as_str(), "body" | "frameset"))
        }))
    }

    pub fn attr(&self,node:usize,name:&str)->Option<&str>{self.dom_attr(node,name).map(DomString::render_projection)}

    pub(crate) fn dom_attr(&self, node: usize, name: &str) -> Option<&DomString> {
        // HTML consumers accept a case-insensitive query, but only the exact
        // lower-case null-namespace attribute drives native HTML behavior.
        let name = if name.bytes().any(|c| c.is_ascii_uppercase()) {
            Cow::Owned(name.to_ascii_lowercase())
        } else { Cow::Borrowed(name) };
        match &self.nodes.get(node)?.kind {
            NodeKind::Element { attrs, .. } => attrs
                .iter()
                .find(|attr| attr.name.html_is(name.as_ref()))
                .map(|attr| &attr.value),
            NodeKind::Text(_) | NodeKind::Cdata(_) | NodeKind::Comment(_) | NodeKind::ProcessingInstruction { .. }
            | NodeKind::DocumentFragment | NodeKind::DocumentType(_) => None,
        }
    }

    /// The indicated element is selected in document tree order, including
    /// elements that currently have no layout box. An ID wins over a legacy
    /// HTML anchor name anywhere in that tree.
    pub(crate) fn indicated_fragment_element(
        &self, fragment: &str, check: impl Fn() -> Result<(), String>,
    ) -> Result<Option<usize>, String> {
        let Some(root) = self.nodes.first() else { return Ok(None) };
        let mut children = vec![root.children.iter().copied()];
        let mut remaining = self.nodes.len() - 1;
        let mut named_anchor = None;
        while let Some(siblings) = children.last_mut() {
            let Some(node) = siblings.next() else {
                children.pop();
                continue;
            };
            check()?;
            remaining = remaining.checked_sub(1).ok_or("Invalid document tree during fragment selection.")?;
            let element = self.nodes.get(node).ok_or("Invalid fragment selection node.")?;
            let NodeKind::Element { tag, .. } = &element.kind else { continue };
            if self.dom_attr(node, "id").and_then(|value| value.scalar().ok()) == Some(fragment) {
                return Ok(Some(node));
            }
            if element.namespace == Namespace::Html {
                if tag == "a" && named_anchor.is_none()
                    && self.dom_attr(node, "name").and_then(|value| value.scalar().ok()) == Some(fragment) {
                    named_anchor = Some(node);
                }
                if self.parked_template(node) { continue; }
            }
            if !element.children.is_empty() { children.push(element.children.iter().copied()); }
        }
        Ok(named_anchor)
    }

    pub(crate) fn fragment_reveal_steps(
        &self, target: usize, check: impl Fn() -> Result<(), String>,
    ) -> Result<Vec<AncestorReveal>, String> {
        let Some(path) = self.fragment_parent_path(target, &check)? else { return Ok(Vec::new()); };
        let mut steps = Vec::new();
        let mut child = target;
        for (parent, _) in path.into_iter().rev() {
            check()?;
            if self.is_hidden_until_found(child) {
                steps.try_reserve(1).map_err(|_| "Cannot reserve fragment reveal step.")?;
                steps.push(AncestorReveal::UntilFound(child));
            }
            if self.is_closed_details(parent)
                && self.first_details_summary_slot(parent, &check)?
                    .map(|slot| self.nodes[parent].children[slot]) != Some(child)
            {
                steps.try_reserve(1).map_err(|_| "Cannot reserve fragment reveal step.")?;
                steps.push(AncestorReveal::Details(parent));
            }
            child = parent;
        }
        Ok(steps)
    }

    pub(crate) fn is_details(&self, node: usize) -> bool {
        self.nodes.get(node).is_some_and(|entry| {
            entry.namespace == Namespace::Html
                && matches!(&entry.kind, NodeKind::Element { tag, .. } if tag == "details")
        })
    }

    pub(crate) fn is_closed_details(&self, node: usize) -> bool {
        self.is_details(node) && self.attr(node, "open").is_none()
    }

    pub(crate) fn is_summary(&self, node: usize) -> bool {
        self.nodes.get(node).is_some_and(|entry| {
            entry.namespace == Namespace::Html
                && matches!(&entry.kind, NodeKind::Element { tag, .. } if tag == "summary")
        })
    }

    pub(crate) fn first_details_summary_slot(
        &self, node: usize, mut check: impl FnMut() -> Result<(), String>,
    ) -> Result<Option<usize>, String> {
        for (slot, &child) in self.nodes[node].children.iter().enumerate() {
            check()?;
            if self.is_summary(child) { return Ok(Some(slot)); }
        }
        Ok(None)
    }

    pub(crate) fn disclosure_activation_target(
        &self, target: usize, check: impl Fn() -> Result<(), String>,
    ) -> Result<Option<(usize, usize)>, String> {
        let Some(path) = self.fragment_parent_path(target, &check)? else { return Ok(None); };
        let mut child = target;
        for (parent, _) in path.into_iter().rev() {
            check()?;
            if self.is_summary(child) {
                if self.is_details(parent)
                    && self.first_details_summary_slot(parent, &check)?
                        .map(|slot| self.nodes[parent].children[slot]) == Some(child)
                {
                    return Ok(Some((child, parent)));
                }
                return Ok(None);
            }
            child = parent;
        }
        Ok(None)
    }

    pub(crate) fn open_closed_details(
        &mut self, node: usize, check: impl Fn() -> Result<(), String>,
    ) -> Result<(), String> {
        if self.is_closed_details(node) {
            let peer = self.first_active_details_peer(node, &check)?;
            check()?;
            let mut name = String::new();
            name.try_reserve_exact("open".len()).map_err(|_| "Cannot reserve details open attribute name.")?;
            name.push_str("open");
            let NodeKind::Element { attrs, .. } = &mut self.nodes[node].kind else { unreachable!() };
            attrs.try_reserve(1).map_err(|_| "Cannot reserve details open attribute.")?;
            attrs.push(Attribute::unqualified(name, String::new()));
            if let Some(peer) = peer {
                let NodeKind::Element { attrs, .. } = &mut self.nodes[peer].kind else { unreachable!() };
                attrs.retain(|attr| !attr.name.html_is("open"));
            }
        }
        Ok(())
    }

    pub(crate) fn connected_fragment_element(
        &self, target: usize, check: impl Fn() -> Result<(), String>,
    ) -> Result<bool, String> {
        if !self.nodes.get(target).is_some_and(|node| matches!(node.kind, NodeKind::Element { .. })) {
            return Ok(false);
        }
        Ok(self.fragment_parent_path(target, check)?.is_some())
    }

    fn fragment_parent_path(
        &self, target: usize, check: impl Fn() -> Result<(), String>,
    ) -> Result<Option<Vec<(usize, std::slice::Iter<'_, usize>)>>, String> {
        let Some(root) = self.nodes.first() else { return Ok(None); };
        let mut path = vec![(0, root.children.iter())];
        let mut remaining = self.nodes.len() - 1;
        while let Some((_, children)) = path.last_mut() {
            let Some(&node) = children.next() else {
                path.pop();
                continue;
            };
            check()?;
            remaining = remaining.checked_sub(1).ok_or("Invalid document tree during fragment revealing.")?;
            let entry = self.nodes.get(node).ok_or("Invalid fragment revealing node.")?;
            if node == target {
                return Ok(Some(path));
            }
            if self.parked_template(node) { continue; }
            if !entry.children.is_empty() { path.push((node, entry.children.iter())); }
        }
        Ok(None)
    }

    pub(crate) fn is_hidden_until_found(&self, node: usize) -> bool {
        self.nodes.get(node).is_some_and(|entry| entry.namespace == Namespace::Html)
            && self.dom_attr(node, "hidden").and_then(|value| value.scalar().ok())
                .is_some_and(|value| value.eq_ignore_ascii_case("until-found"))
    }

    pub(crate) fn toggle_details_from_summary(&mut self, node: usize) -> Result<(), String> {
        if self.is_closed_details(node) {
            self.open_closed_details(node, || Ok(()))
        } else {
            if self.is_details(node) {
                if let NodeKind::Element { attrs, .. } = &mut self.nodes[node].kind {
                    attrs.retain(|attr| !attr.name.html_is("open"));
                }
            }
            Ok(())
        }
    }

    pub(crate) fn remove_hidden_until_found(&mut self, node: usize) {
        if self.is_hidden_until_found(node) {
            if let NodeKind::Element { attrs, .. } = &mut self.nodes[node].kind {
                attrs.retain(|attr| !attr.name.html_is("hidden"));
            }
        }
    }
}

#[derive(Debug)]
pub struct Node {
    pub kind: NodeKind,
    pub children: Vec<usize>,
    /// Persistent provenance from document parsing or a supported DOM creation path.
    pub namespace: Namespace,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Namespace {
    None,
    Html,
    Svg,
    UnknownForeign,
    // Known non-HTML/SVG Element URI (including null), owned in expanded_name.
    Other,
}

impl Namespace {
    pub(crate) fn element_uri(self) -> Option<&'static str> {
        match self {
            Self::Html => Some("http://www.w3.org/1999/xhtml"),
            Self::Svg => Some("http://www.w3.org/2000/svg"),
            Self::None | Self::UnknownForeign | Self::Other => None,
        }
    }

    pub(crate) fn is_foreign(self) -> bool {
        matches!(self, Self::Svg | Self::UnknownForeign | Self::Other)
    }
}

#[derive(Debug)]
pub struct AttributeName {
    pub qualified: DomString,
    /// Zero or one owned record; null-namespace names allocate no metadata.
    pub namespace: Vec<AttributeNamespace>,
}

#[derive(Debug)]
pub struct AttributeNamespace {
    pub uri: DomString,
    pub prefix: Option<DomString>,
    pub local: DomString,
}

impl AttributeName {
    pub(crate) fn namespace_storage(namespace:Option<AttributeNamespace>)->Result<Vec<AttributeNamespace>,String>{let mut records=Vec::new();if let Some(namespace)=namespace{records.try_reserve_exact(1).map_err(|_|"Cannot reserve attribute namespace record.")?;records.push(namespace);}Ok(records)}
    pub fn unqualified(qualified: String) -> Self { Self { qualified:qualified.into(), namespace: Vec::new() } }
    pub(crate) fn unqualified_dom(qualified:DomString)->Self{Self{qualified,namespace:Vec::new()}}
    pub fn namespace_uri(&self) -> Option<&DomString> { self.namespace.first().map(|ns| &ns.uri) }
    pub fn prefix(&self) -> Option<&DomString> { self.namespace.first().and_then(|ns| ns.prefix.as_ref()) }
    pub fn local(&self) -> &DomString { self.namespace.first().map_or(&self.qualified, |ns| &ns.local) }
    pub fn html_is(&self, name: &str) -> bool { self.namespace.is_empty() && self.qualified == name }
    pub fn matches(&self, namespace: Option<&str>, local: &str) -> bool {
        self.matches_dom(namespace.map(crate::dom_string::DomStringRef::Scalar),local)
    }
    pub(crate) fn matches_dom(&self,namespace:Option<crate::dom_string::DomStringRef<'_>>,local:&str)->bool{self.matches_names(namespace,crate::dom_string::DomStringRef::Scalar(local))}
    pub(crate) fn matches_names(&self,namespace:Option<crate::dom_string::DomStringRef<'_>>,local:crate::dom_string::DomStringRef<'_>)->bool{
        let equal=match(self.namespace_uri(),namespace){(None,None)=>true,(Some(a),Some(b))=>a.view().same_units(b),_=>false};equal&&self.local().view().same_units(local)
    }
    pub fn same_expanded_name(&self, other: &Self) -> bool { self.matches_names(other.namespace_uri().map(DomString::view), other.local().view()) }
    pub fn bytes(&self) -> usize {
        self.namespace.len()*std::mem::size_of::<AttributeNamespace>() + self.qualified.used_bytes() + self.namespace.first().map_or(0, |ns| ns.uri.used_bytes() + ns.local.used_bytes() + ns.prefix.as_ref().map_or(0, DomString::used_bytes))
    }
    pub(crate) fn owned_bytes(&self)->usize {
        self.namespace.capacity()*std::mem::size_of::<AttributeNamespace>()+self.qualified.capacity()+self.namespace.first().map_or(0,|ns|ns.uri.capacity()+ns.local.capacity()+ns.prefix.as_ref().map_or(0,DomString::capacity))
    }
    // Callers charge bytes before cloning retained native metadata.
    pub fn copy(&self) -> Result<Self,String> {
        Ok(Self { qualified: self.qualified.try_clone()?, namespace: Self::namespace_storage(self.namespace.first().map(|ns|
            Ok::<_,String>(AttributeNamespace { uri: ns.uri.try_clone()?, prefix: ns.prefix.as_ref().map(DomString::try_clone).transpose()?, local: ns.local.try_clone()? })).transpose()?)? })
    }
}

#[derive(Debug)]
pub struct Attribute {
    pub name: AttributeName,
    pub value: DomString,
}

impl Attribute {
    pub fn unqualified(name: String, value: String) -> Self { Self { name: AttributeName::unqualified(name), value:value.into() } }
    pub fn bytes(&self) -> usize { self.name.bytes() + self.value.used_bytes() }
    pub(crate) fn owned_bytes(&self)->usize{self.name.owned_bytes()+self.value.capacity()}
}

#[derive(Debug)]
pub enum NodeKind {
    Element {
        tag: String,
        expanded_name: Vec<ExpandedElementName>,
        id: Option<String>,
        href: Option<String>,
        attrs: Vec<Attribute>,
    },
    Text(DomString),
    Cdata(DomString),
    // Non-rendering DOM Comment data retained with its real parent and order.
    Comment(DomString),
    ProcessingInstruction { target: String, data: DomString },
    // A genuine detached Node container; insertion splices its children.
    DocumentFragment,
    DocumentType(DocumentTypeData),
}

impl NodeKind {
    pub(crate) fn character_dom_string(&self)->Option<&DomString>{
        match self {Self::Text(data)|Self::Cdata(data)|Self::Comment(data)|Self::ProcessingInstruction {data,..}=>Some(data),_=>None}
    }
    pub(crate) fn character_data(&self) -> Option<&str> {
        match self {
            Self::Text(data) | Self::Cdata(data) | Self::Comment(data) | Self::ProcessingInstruction { data, .. } => Some(data),
            Self::Element { .. } | Self::DocumentFragment | Self::DocumentType(_) => None,
        }
    }

    pub(crate) fn character_data_capacity(&self) -> Option<usize> {
        match self {
            Self::Text(data) | Self::Cdata(data) | Self::Comment(data) | Self::ProcessingInstruction { data, .. } => Some(data.capacity()),
            Self::Element { .. } | Self::DocumentFragment | Self::DocumentType(_) => None,
        }
    }

    pub(crate) fn is_nonrendered_node(&self) -> bool {
        matches!(self, Self::Comment(_) | Self::ProcessingInstruction { .. } | Self::DocumentType(_))
    }
}

pub fn parse(input: &str) -> Document {
    parse_internal(input, None, false, None, None).expect("Document parsing retains its bounded prefix behavior.")
}

#[derive(Clone, Copy)]
struct LoadedTree<'a> {
    nodes: usize,
    check_cancel: &'a dyn Fn() -> Result<(), String>,
}

pub(crate) fn parse_loaded_document(
    input: &str,
    check_cancel: &dyn Fn() -> Result<(), String>,
) -> Result<Document, String> {
    parse_loaded_document_with_scripting(input, false, check_cancel)
}

pub(crate) fn parse_loaded_document_with_scripting(
    input: &str, scripting: bool, check_cancel: &dyn Fn() -> Result<(), String>,
) -> Result<Document, String> {
    let mut document = parse_internal(input, None, scripting, Some(LoadedTree {
        nodes: MAX_LOADED_DOCUMENT_NODES,
        check_cancel,
    }), None)?;
    document.scripting_enabled = scripting;
    Ok(document)
}

/// Inert documents reuse the tokenizer with cancellation and strict capacity
/// admission. The returned index identifies the actual retained doctype node.
pub(crate) fn parse_inert_html(
    input: &str, nodes: usize, check_cancel: &dyn Fn() -> Result<(), String>,
) -> Result<(Document, Option<usize>), String> {
    let mut doctype = None;
    let parsed = parse_internal(
        input, None, false, Some(LoadedTree { nodes, check_cancel }), Some(&mut doctype),
    )?;
    Ok((parsed, doctype))
}

/// Checked fragment subset. The context sets the tokenizer state directly;
/// callers never create a source wrapper that markup could escape. Unsupported
/// tree-builder recovery and declaration forms reject explicitly.
pub(crate) fn parse_fragment(input: &str, context: &str, scripting: bool) -> Result<Document, String> {
    checked_fragment(input,context,scripting,false)
}

// Range result publication has native passive-SVG admission. Reuse the
// checked island builder while retaining each other producer's existing path.
pub(crate) fn parse_contextual_fragment(input:&str,context:&str,scripting:bool)->Result<Document,String>{
    checked_fragment(input,context,scripting,true)
}

// Literal tokenizer contexts share the same context/scripting decision for
// scalar and exact UTF-16 input. RCDATA and general markup stay separate.
pub(crate) fn contextual_raw_text_context(context:&str,scripting:bool)->bool{
    matches!(context,"script"|"style"|"xmp"|"iframe"|"noembed"|"noframes"|"plaintext")
        ||context=="noscript"&&scripting
}

pub(crate) fn contextual_text_context(context:&str,scripting:bool)->bool{
    matches!(context,"title"|"textarea")||contextual_raw_text_context(context,scripting)
}

pub(crate) fn parse_contextual_fragment_units(input:&[u16],context:&str,scripting:bool,available:usize)->Result<Document,String>{
    if !contextual_text_context(context,scripting){return Err("Contextual fragment raw UTF-16 markup outside supported text contexts is not implemented.".into());}
    // NULL is handled in these literal tokenizer states; surrogate input is
    // retained as-is. DOMString supplies shared exact newline normalization.
    let mut units=Vec::new();units.try_reserve_exact(input.len()).map_err(|_|"Cannot reserve HTML literal input units.")?;
    units.extend(input.iter().map(|&unit|if unit==0{0xfffd}else{unit}));
    let temporary=units.capacity().checked_mul(std::mem::size_of::<u16>()).ok_or("HTML literal input backing overflow.")?;
    let remaining=available.checked_sub(temporary).ok_or("HTML literal input backing allowance exhausted.")?;
    let mut text=DomString::from_units(&units,remaining)?;drop(units);text.normalize_newlines();
    if matches!(context,"title"|"textarea"){
        // Normalize source newlines before decoding. A CR emitted by a
        // numeric reference is output data and must not be normalized again.
        let remaining=available.checked_sub(text.capacity()).ok_or("RCDATA source backing allowance exhausted.")?;
        let decoded=if let Some(units)=text.raw_units(){
            named_references::decode_units(units,false,remaining,None)?
        }else{
            let decoded=named_references::decode(text.scalar()?,false,None)?;
            if decoded.capacity()>remaining{return Err("Decoded RCDATA storage allowance exhausted.".into());}
            DomString::from(decoded)
        };
        text=decoded;
    }
    let mut parsed=parse_contextual_fragment("",context,scripting)?;
    if !text.is_empty(){
        parsed.nodes.try_reserve(1).map_err(|_|"Cannot reserve HTML literal Text.")?;
        parsed.nodes[0].children.try_reserve(1).map_err(|_|"Cannot reserve HTML literal Text edge.")?;
        parsed.nodes.push(Node{kind:NodeKind::Text(text),namespace:Namespace::None,children:Vec::new()});
        parsed.nodes[0].children.push(1);
    }
    Ok(parsed)
}

fn checked_fragment(input:&str,context:&str,scripting:bool,contextual_svg:bool)->Result<Document,String>{
    // Cell contents use the ordinary in-body fragment path. The checked
    // token loop still rejects row/cell boundaries and table recovery, so
    // input cannot close the context or create siblings in the outer row.
    if !matches!(context, "td" | "th" | "div" | "span" | "p" | "a" | "section" | "article" | "main" | "header" | "footer" | "aside" | "nav" | "li" | "ul" | "ol" | "dl" | "dt" | "dd" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "em" | "b" | "strong" | "i" | "u" | "small" | "label" | "pre" | "blockquote" | "body" | "title" | "textarea" | "script" | "style" | "xmp" | "iframe" | "noembed" | "noframes" | "plaintext" | "select" | "optgroup" | "option" | "template" | "noscript") {
        return Err("HTML fragment parsing for this element context is not implemented.".into());
    }
    parse_internal_with_svg(input, Some(context), scripting, None, None, contextual_svg)
}

pub(crate) fn svg_dom_name(name:&str)->bool{svg_namespace::dom_name(name)}
pub(crate) fn svg_dom_attribute(tag:&str,name:&AttributeName,value:&str)->bool{svg_namespace::dom_attribute(tag,name,value)}
pub(crate) fn svg_dom_transfer(node:&Node)->bool{node.namespace==Namespace::Svg&&match &node.kind{NodeKind::Element{tag,attrs,..}=>svg_dom_name(tag)&&attrs.iter().all(|attr|svg_dom_attribute(tag,&attr.name,&attr.value)),_=>false}}

pub(crate) use foreign_content::{html_name, resource_name};
pub(crate) use crate::custom_element_name::valid as valid_custom_element_name;


fn parse_internal(
    input: &str,
    context: Option<&str>,
    scripting: bool,
    loaded: Option<LoadedTree<'_>>,
    inert_doctype: Option<&mut Option<usize>>,
) -> Result<Document, String> {
    parse_internal_with_svg(input,context,scripting,loaded,inert_doctype,false)
}

fn parse_internal_with_svg(
    input:&str,context:Option<&str>,scripting:bool,loaded:Option<LoadedTree<'_>>,
    mut inert_doctype:Option<&mut Option<usize>>,contextual_svg:bool,
)->Result<Document,String>{
    let checked = context.is_some();
    // Full documents use the specified foreign insertion rules. Fragments keep
    // a checked passive SVG subset and refuse everything else.
    let native_foreign = !checked;
    let template_svg = context == Some("template");
    let track_details_groups = !checked && inert_doctype.is_none();
    let mut has_open_named_details = false;
    let checked_svg = template_svg || contextual_svg;
    let mut initial=context.is_none();
    if let Some(loaded) = loaded { (loaded.check_cancel)()?; }
    let node_limit = loaded.map_or(MAX_NODES, |loaded| loaded.nodes);
    let fail_on_capacity = checked || loaded.is_some();
    let formatting_limits=loaded.unwrap_or(LoadedTree{nodes:node_limit,check_cancel:&||Ok(())});
    let node_limit_error = || if checked {
        "HTML fragment node limit reached.".into()
    } else {
        format!("HTML document node limit reached ({node_limit} nodes).")
    };
    // HTML input preprocessing happens before tokenization, so an LF produced
    // by a numeric reference remains distinct from a literal source CR.
    let normalized = if input.contains('\r') {
        Cow::Owned(input.replace("\r\n", "\n").replace('\r', "\n"))
    } else {
        Cow::Borrowed(input)
    };
    let input = normalized.as_ref();
    let text_context = context.is_some_and(|name| contextual_text_context(name,scripting));
    if checked && input.contains('\0') && !text_context {
        return Err("HTML fragment NULL handling outside text-only contexts is not implemented.".into());
    }
    let mut document = Document {
        kind:DocumentKind::Html,mode:if context.is_none(){DocumentMode::Quirks}else{DocumentMode::NoQuirks},
        stylesheet_limits: crate::css::StylesheetLimits::default(),
        media_environment: None,
        title: String::new(),
        content_type: "text/html".into(),
        encoding: crate::text_codec::Encoding::UTF8,
        response_referrer_policy: None,
        meta_referrer_policy: None,
        scripting_enabled: false,
        nonce_unsafe_nodes: HashSet::new(),
        withheld_inline_styles: HashSet::new(),
        ordinary_templates: HashSet::new(),
        style_policy: crate::csp::PolicySet::default(),
        cssom_style_authorized: HashSet::new(),
        mutated_style_attributes: HashSet::new(),
        pending_scroll_styles: crate::css::pending_scroll::Store::new(),
        parser_script_failures: Vec::new(),
        parser_async_scripts: None,
        initial_details_closed: Vec::new(),
            native_focus: crate::html::NativeNode::default(),
            native_hover: crate::html::NativeNode::default(),
            fragment_target: crate::html::NativeNode::default(),
            fragment_focus_start: crate::html::NativeNode::default(),
        nodes: vec![Node {
            kind: NodeKind::Element {expanded_name:Vec::new(),
                tag: context.unwrap_or("#document").into(),
                id: None,
                href: None,
                attrs: Vec::new(),
            },
            children: Vec::new(),
            namespace: Namespace::None,
        }],
    };
    if text_context {
        let text = if matches!(context, Some("title" | "textarea")) {
            named_references::decode(input, false, loaded.map(|tree| tree.check_cancel))?.replace('\0', "\u{fffd}")
        } else {
            html_raw_text(input, loaded.map(|tree| tree.check_cancel))?
        };
        if !append_text_value(&mut document, 0, text, node_limit)? { return Err(node_limit_error()); }
        document.scripting_enabled = scripting;
        return Ok(document);
    }
    let mut stack = vec![0];
    let mut initial_templates = template_initial::InitialTemplates::new(context == Some("template"))?;
    let mut structure = loaded.filter(|_| !checked).map(|_|document_structure::Structure::new(scripting));
    let mut tables = table_construction::Tables::default();
    let mut formatting=active_formatting::Formatting::default();
    let mut position = 0;
    let mut title_seen = false;
    let mut plaintext = false;
    // If unsupported foreign recovery escapes through an unrelated ancestor,
    // later elements cannot safely be classified from this subset's stack.
    let mut uncertain_foreign_recovery = false;
    let mut svg = svg_namespace::Island::default();
    let mut ignore_initial_lf = None;
    let mut fragment_table = None;
    let mut tokens = 0u8;

    while position < input.len() {
        if tokens == 0 {
            if let Some(loaded) = loaded { (loaded.check_cancel)()?; }
        }
        tokens = tokens.wrapping_add(1);
        let parent = *stack.last().unwrap();
        let rest = &input[position..];
        if plaintext || !rest.starts_with('<') {
            let end = if plaintext { input.len() } else { position + rest.find('<').unwrap_or(rest.len()) };
            if native_foreign && !plaintext && foreign_content::owns_text(&document, &stack) {
                let text = named_references::decode(&input[position..end], false, loaded.map(|tree| tree.check_cancel))?;
                if !foreign_content::text(&mut document, parent, text, node_limit, loaded.map(|tree| tree.check_cancel))? {
                    if fail_on_capacity { return Err(node_limit_error()); }
                    break;
                }
                position = end;
                continue;
            }
            if svg.root.is_some() && !input[position..end].bytes().all(|b| tag_space(b, true)) {
                return Err("Template SVG only admits whitespace between supported shapes.".into());
            }
            if let Some(start)=&mut structure {
                let mut text=if plaintext {html_raw_text(&input[position..end],loaded.map(|tree| tree.check_cancel))?}
                    else {named_references::decode(&input[position..end], false, loaded.map(|tree| tree.check_cancel))?};
                // The next decoded token is checked before DATA NUL filtering,
                // table text buffering or active formatting can consume it.
                if ignore_initial_lf.take() == Some(parent) && text.starts_with('\n') { text.remove(0); }
                if initial && text.bytes().any(|b|!matches!(b,9|10|12|13|32)){initial=false;}
                let check=loaded.unwrap().check_cancel;
                let html_data=!uncertain_foreign_recovery && start.supports_data_nulls(&document,&stack);
                if let Some(text)=tables.characters(&mut document,&mut stack,text,node_limit,check,html_data)? {
                    start.text(&mut document,&mut stack,text,node_limit,&mut formatting,check,html_data)?;
                }
                position=end;continue;
            }
            let before_root=context.is_none()&&parent==0&&!document.nodes[0].children.iter().any(|&node|matches!(document.nodes[node].kind,NodeKind::Element{..}));
            if before_root {
                let source=&input[position..end];let trimmed=source.trim_start_matches(|ch:char|ch.is_ascii()&&tag_space(ch as u8,true));
                position+=source.len()-trimmed.len();if position==end{continue;}
            }
            if initial {initial=false;}


            let appended = if checked {
                let mut text = named_references::decode(&input[position..end], false, loaded.map(|tree| tree.check_cancel))?;
                if fragment_table.is_some() {
                    for chunk in text.as_bytes().chunks(RAW_TEXT_CHECK_BYTES) {
                        if let Some(loaded) = loaded { (loaded.check_cancel)()?; }
                        if chunk.iter().any(|&byte| !tag_space(byte, true)) { return Err(fragment_table_error()); }
                    }
                }
                if ignore_initial_lf.take() == Some(parent) && text.starts_with('\n') { text.remove(0); }
                if !text.is_empty() && fragment_table.is_none(){formatting.reconstruct(&mut document,&mut stack,node_limit,None)?;}
                append_text_value(&mut document, *stack.last().unwrap(), text, node_limit)?
            } else if plaintext {
                append_text_value(&mut document, parent,
                    html_raw_text(&input[position..end], loaded.map(|tree| tree.check_cancel))?, node_limit)?
            } else { append_text(&mut document, parent, &input[position..end], node_limit)? };
            if !appended {
                if fail_on_capacity { return Err(node_limit_error()); }
                break;
            }
            position = end;
            continue;
        }
        if rest.starts_with("</>") { position += 3; continue; }
        ignore_initial_lf = None;

        let comment = rest.strip_prefix("<!--");
        let doctype_open = rest.get(..9).is_some_and(|prefix| prefix.eq_ignore_ascii_case("<!doctype"));
        let bogus_end = rest.starts_with("</")
            && rest.as_bytes().get(2).is_some_and(|byte| !byte.is_ascii_alphabetic());
        if comment.is_some() || rest.starts_with("<!") && !doctype_open || bogus_end {
            let check = loaded.map(|tree| tree.check_cancel);
            let foreign_cdata = rest.starts_with("<![CDATA[") && if native_foreign { foreign_content::current(&document, &stack) }
                else { uncertain_foreign_recovery || svg.root.is_some()
                    || parent != 0 && document.nodes[parent].namespace != Namespace::Html };
            tables.flush(&mut document,&mut stack,&mut formatting,node_limit)?;
            if foreign_cdata {
                if checked { return Err("HTML fragment declaration/comment tokens are not implemented.".into()); }
                let (text, consumed) = foreign_content::cdata(rest, check)?;
                position += consumed;
                let appended = if foreign_content::owns_text(&document, &stack) {
                    foreign_content::text(&mut document, parent, text, node_limit, check)?
                } else if let (Some(start), Some(check)) = (&mut structure, check) {
                    // An integration point uses the current HTML character rules.
                    let html_data = start.supports_data_nulls(&document, &stack);
                    if let Some(text) = tables.characters(&mut document, &mut stack, text, node_limit, check, html_data)? {
                        start.text(&mut document, &mut stack, text, node_limit, &mut formatting, check, html_data)?;
                    }
                    true
                } else { append_text_value(&mut document, parent, text, node_limit)? };
                if !appended {
                    if fail_on_capacity { return Err(node_limit_error()); }
                    break;
                }
                continue;
            }
            let parent=*stack.last().unwrap();
            let parent=if native_foreign&&foreign_content::current(&document,&stack){parent}else{structure.as_ref().map_or(parent,|s|s.comment_parent(parent))};
            // A comment neither leaves the current tree context nor terminates
            // a checked SVG island. Its data never reenters markup scanning.
            let (data, consumed) = if let Some(comment) = comment {
                let (data, consumed) = comments::token(comment, check)?;
                (data, 4 + consumed)
            } else {
                let (data, consumed) = comments::bogus(&rest[2..], check)?;
                (data, 2 + consumed)
            };
            if document.nodes.len()>=node_limit {
                if fail_on_capacity{return Err(node_limit_error());}break;
            }
            let data=comments::copy_data(data, check)?;
            append_markup_leaf(&mut document,parent,NodeKind::Comment(data.into()))?;
            position+=consumed;continue;
        }
        if doctype_open {
            // Fragments consume the token but never enter the initial document branch.
            tables.flush(&mut document,&mut stack,&mut formatting,node_limit)?;
            let token=doctype::read(&rest[9..],loaded.map(|loaded|loaded.check_cancel))?;
            if initial {
                if document.nodes.len()==node_limit {if fail_on_capacity{return Err(node_limit_error());}break;}
                document.nodes.try_reserve(1).map_err(|_|"Cannot reserve native doctype node.")?;
                document.nodes[0].children.try_reserve(1).map_err(|_|"Cannot reserve native doctype child link.")?;
                let node=document.nodes.len();document.mode=token.mode;
                document.nodes.push(Node{kind:NodeKind::DocumentType(token.data),namespace:Namespace::None,children:Vec::new()});
                document.nodes[0].children.push(node);
                if let Some(doctype)=inert_doctype.as_deref_mut(){*doctype=Some(node);}
                initial=false;
            }
            position+=9+token.consumed;continue;
        }
        if rest.starts_with("<?") {
            let (token,consumed)=processing_instructions::read(rest,loaded.map(|load|load.check_cancel))?;
            if !matches!(token,processing_instructions::Token::Eof) {
                tables.flush(&mut document,&mut stack,&mut formatting,node_limit)?;
                if document.nodes.len()>=node_limit {
                    if fail_on_capacity {return Err(node_limit_error());}break;
                }
                let parent=*stack.last().unwrap();
            let parent=if native_foreign&&foreign_content::current(&document,&stack){parent}else{structure.as_ref().map_or(parent,|s|s.comment_parent(parent))};
                if let Some(kind)=token.into_kind(loaded.map(|tree| tree.check_cancel))? {append_markup_leaf(&mut document,parent,kind)?;}
            }
            position+=consumed;continue;
        }
        let mut tag = match read_tag_mode(input, position, checked, loaded.map(|tree| tree.check_cancel))? {
            TagToken::Complete(tag) => tag,
            TagToken::Incomplete => break,
            TagToken::Unsupported(error) => return Err(error.into()),
            TagToken::NotATag => {
                if fragment_table.is_some() { return Err(fragment_table_error()); }
                if svg.root.is_some() {
                    return Err("Template SVG contains a malformed tag.".into());
                }
                if native_foreign && foreign_content::owns_text(&document, &stack) {
                    if !append_text_value(&mut document, parent, "<".into(), node_limit)? {
                        if fail_on_capacity { return Err(node_limit_error()); }
                        break;
                    }
                    position += 1;
                    continue;
                }
                if let Some(start)=&mut structure{
                    initial=false;
                    let check=loaded.unwrap().check_cancel;
                    let html_data=!uncertain_foreign_recovery && start.supports_data_nulls(&document,&stack);
                    if let Some(text)=tables.characters(&mut document,&mut stack,"<".into(),node_limit,check,html_data)? {
                        start.text(&mut document,&mut stack,text,node_limit,&mut formatting,check,html_data)?;
                    }
                    position+=1;continue;
                }
                if checked {formatting.reconstruct(&mut document,&mut stack,node_limit,None)?;}
                if !append_text(&mut document, *stack.last().unwrap(), "<", node_limit)? {
                    if fail_on_capacity { return Err(node_limit_error()); }
                    break;
                }
                position += 1;
                continue;
            }
        };
        if !uncertain_foreign_recovery {
            initial_templates.observe_original_start(&document, &stack, &tag);
        }
        if initial {initial=false;}
        position = tag.end;
        if native_foreign {
            let made = document.nodes.len();
            match foreign_content::tag(&mut document, &mut stack, &mut tag, node_limit, fail_on_capacity)? {
                foreign_content::Action::Html => {}
                foreign_content::Action::Consumed => {
                    if document.nodes.len() > made { formatting.topology.linked(made, parent)?; }
                    continue;
                }
                foreign_content::Action::Full => break,
            }
        }
        let mut foster=false;
        let structural_parent=if let Some(start)=&mut structure {
            tables.flush(&mut document,&mut stack,&mut formatting,node_limit)?;
            let active=tables.has_active(&stack);
            if active {
                match tables.tag(&mut document,&mut stack,&tag,node_limit,&mut formatting)? {
                    table_construction::Action::Consumed=>continue,
                    table_construction::Action::Foster=>foster=true,
                    table_construction::Action::Normal=>{}
                }
            }
            let parent=match start.tag(&mut document,&mut stack,&mut tag,node_limit,loaded.unwrap().check_cancel)? {
                document_structure::Action::Consumed=>continue,
                document_structure::Action::AtHead(head)=>Some(head),
                document_structure::Action::Normal=>None,
            };
            if !active && matches!(tables.tag(&mut document,&mut stack,&tag,node_limit,&mut formatting)?,table_construction::Action::Consumed){continue;}
            parent
        }else{None};

        let starts_template_svg = checked_svg && tag.name == "svg" && !tag.closing;
        let inside_template_svg = checked_svg && svg.root.is_some();
        if checked {
            // Template contents form a fresh HTML scope. End tags inside one
            // cannot close an ancestor in the surrounding fragment.
            let scope_start = stack.iter().rposition(|&node| matches!(&document.nodes[node].kind,NodeKind::Element{tag,..} if tag=="template")).unwrap_or(0);
            let scope = &stack[scope_start..];
            checked_select_tag(scope, &document, &tag.name, tag.closing)?;
            if let Some(table) = fragment_table {
                if *stack.last().unwrap() != table || tag.name != "table" || !tag.closing
                    || !tag.clean_syntax || tag.self_closing || !tag.attrs.is_empty() {
                    return Err(fragment_table_error());
                }
                fragment_table = None;
            } else if tag.name == "table" {
                checked_fragment_table_start(&tag, &stack, &document)?;
            }
            if template_svg && tag.name=="template" && svg.root.is_none() && tag.closing {
                if scope_start>0 {stack.truncate(scope_start);formatting.clear_to_marker();}continue;
            }
            if tag.name == "textarea" && (tag.closing || tag.self_closing || !tag.clean_syntax) {
                return Err("HTML fragment TEXTAREA requires an ordinary start tag and a matching end tag.".into());
            }
            if matches!(tag.name.as_str(), "html" | "head" | "body" | "frameset" | "frame" | "caption" | "colgroup" | "col" | "tbody" | "thead" | "tfoot" | "tr" | "td" | "th" | "math" | "image" | "xmp" | "noembed" | "noframes" | "plaintext" | "listing")
                || tag.name == "picture" && (context != Some("template") || svg.root.is_some())
                || tag.name == "template" && (!template_svg || svg.root.is_some())
                || tag.name == "svg" && !(starts_template_svg || inside_template_svg) {
                return Err(format!("HTML fragment structural, table/select or foreign-content recovery is not implemented (tag {:.32}, closing {}, context {:.32}).",tag.name,tag.closing,context.unwrap_or("#document")));
            }
            if (starts_template_svg || inside_template_svg) && !tag.closing {
                if let Some((kind,name))=svg_namespace::template_refusal(&tag){
                    return Err(format!("Template SVG contains an unsupported {kind}: {name:.64} (element {:.64}).",tag.name));
                }
            }
            if !tag.closing {
                if scope.iter().skip(1).any(|&node| matches!(&document.nodes[node].kind, NodeKind::Element {tag: open, ..} if open == "p" && tag.name == "listing")) {
                    return Err("HTML fragment implied definition/heading/block recovery is not implemented.".into());
                }
            }
        }

        let mut close_inserted_paragraph = false;
        if tag.closing {
            let parent=*stack.last().unwrap();
            // Foreign end tags were dispatched above. Whatever remains uses the HTML rules.
            let html_rules = native_foreign || parent == 0 || document.nodes[parent].namespace == Namespace::Html;
            if fail_on_capacity && html_rules && fragment_formatting(&tag.name) && formatting.end(&mut document,&mut stack,&tag.name,&mut tables,formatting_limits)? {continue;}
            if let Some(root) = svg.root {
                let exact = tag.clean_syntax && tag.attrs.is_empty() && !tag.self_closing &&
                    matches!(&document.nodes[parent].kind, NodeKind::Element { tag: open, .. } if open == &tag.name);
                if !exact {
                    return Err("Template SVG requires matching end tags.".into());
                } else if parent == root {
                    svg_namespace::publish(&mut document.nodes[root..]);
                    svg.root = None;
                }
            }
            if html_rules
                && close_scoped_end(&mut stack, &document, &tag.name) {
                continue;
            }
            if !uncertain_foreign_recovery
                && html_rules
                && matches!(tag.name.as_str(), "p" | "br") {
                if initial_templates.is_initial(&stack) { continue; }
                if tag.name == "p" && close_paragraph_in_button_scope(&mut stack, &document) {
                    continue;
                }
                // Recover through the ordinary insertion path after document,
                // table and checked foreign-context dispatch. End-token
                // attributes never belong to either recovered element.
                close_inserted_paragraph = tag.name == "p";
                tag.closing = false;
                tag.self_closing = false;
                tag.clean_syntax = true;
                tag.duplicate_attributes = false;
                tag.id = None;
                tag.href = None;
                tag.attrs.clear();
                if structure.is_some() {
                    match tables.tag(&mut document, &mut stack, &tag, node_limit, &mut formatting)? {
                        table_construction::Action::Consumed => continue,
                        table_construction::Action::Foster => foster = true,
                        table_construction::Action::Normal => {}
                    }
                }
            } else {
                let floor=if template_svg {stack.iter().rposition(|&node|matches!(&document.nodes[node].kind,NodeKind::Element{tag,..} if tag=="template")).unwrap_or(0)}else{0};
                // Native generic ends stop at a special element before their
                // target. Keep specialized and foreign fallback routes intact.
                let index = if !uncertain_foreign_recovery
                    && html_rules
                    && !fragment_formatting(&tag.name)
                    && !matches!(tag.name.as_str(), "form" | "template" | "applet" | "marquee" | "object"
                        | "html" | "head" | "body" | "frameset" | "frame" | "table" | "caption"
                        | "col" | "colgroup" | "tbody" | "thead" | "tfoot" | "tr" | "td" | "th") {
                    find_generic_end(&stack, &document, &tag.name, floor)
                } else {
                    stack.iter().enumerate().rfind(|(index,node)| *index>floor && matches!(&document.nodes[**node].kind,NodeKind::Element{tag:name,..} if name==&tag.name)
                        && (!native_foreign || document.nodes[**node].namespace == Namespace::Html)).map(|(index,_)|index)
                };
                // Except for TEMPLATE, an integration point hides these open elements.
                let index = index.filter(|&index| !native_foreign || tag.name == "template"
                    || !stack[index + 1..].iter().any(|&node| foreign_content::boundary(&document, node)));
                if let Some(index) = index {
                    if index > 0 {
                        if structure.is_some() && tables.blocks_end(&document,&stack,index) {continue;}
                        if fail_on_capacity && document.nodes[stack[index]].namespace==Namespace::Html && matches!(tag.name.as_str(),"template"|"object"|"applet"|"marquee") {formatting.clear_to_marker();}
                        if document.nodes[*stack.last().unwrap()].namespace == Namespace::UnknownForeign
                            && document.nodes[stack[index]].namespace != Namespace::UnknownForeign
                        {
                            uncertain_foreign_recovery = true;
                        }
                        stack.truncate(index);
                    }
                }
                continue;
            }
        }

        let was_foreign = document.nodes[*stack.last().unwrap()].namespace == Namespace::UnknownForeign;
        if fail_on_capacity && !uncertain_foreign_recovery {
            close_ruby_annotation_start(&mut stack, &document, &tag.name);
        }
        let native_paragraph_start = structure.is_some() && !uncertain_foreign_recovery
            && matches!(tag.name.as_str(), "pre" | "listing" | "xmp")
            && (native_foreign || matches!(document.nodes[*stack.last().unwrap()].namespace, Namespace::None | Namespace::Html));
        // XMP closes a paragraph before reconstructing formatting, while only
        // PRE/LISTING consume an immediately following LF token.
        let native_preformatted = native_paragraph_start && matches!(tag.name.as_str(), "pre" | "listing");
        if tag.name == "button" && !uncertain_foreign_recovery || native_paragraph_start {
            let current = *stack.last().unwrap();
            if native_foreign || current == 0 || document.nodes[current].namespace == Namespace::Html {
                let previous_depth = stack.len();
                // These native starts close their target before insertion or
                // any active formatting reconstruction for the incoming token.
                if native_paragraph_start {
                    close_paragraph_in_button_scope(&mut stack, &document);
                } else {
                    close_scoped_end(&mut stack, &document, "button");
                }
                if stack.len() < previous_depth && structure.is_some() {
                    // Closure can expose a table parent after the original
                    // placement decision. Refresh before insertion or active
                    // formatting consumes foster insertion state.
                    foster = match tables.tag(&mut document, &mut stack, &tag, node_limit, &mut formatting)? {
                        table_construction::Action::Consumed => continue,
                        table_construction::Action::Foster => true,
                        table_construction::Action::Normal => false,
                    };
                }
            }
        }
        let native_plaintext = tag.name == "plaintext" && !uncertain_foreign_recovery
            && svg.root.is_none() && (native_foreign || matches!(document.nodes[*stack.last().unwrap()].namespace,
                Namespace::None | Namespace::Html));
        if !native_paragraph_start && (tag.name != "plaintext" || native_plaintext) {
            close_implied(&mut stack, &document, &tag.name);
        }
        if fail_on_capacity && !was_foreign && structural_parent.is_none() && active_formatting::reconstructs_on_start(&tag.name) {
            if tag.name=="a"{formatting.end(&mut document,&mut stack,&tag.name,&mut tables,formatting_limits)?;}
            let table_foster=foster;
            if formatting.reconstruct(&mut document,&mut stack,node_limit,foster.then_some(&mut tables))? {foster=false;}
            if tag.name=="nobr" && formatting.close_nested_nobr(&mut document,&mut stack,&mut tables,formatting_limits)? {
                foster=table_foster && table_construction::foster_target(&document,*stack.last().unwrap());
                if formatting.reconstruct(&mut document,&mut stack,node_limit,foster.then_some(&mut tables))? {foster=false;}
            }
        }
        let parent = if foster {tables.foster_location(&document)?.0} else {structural_parent.unwrap_or_else(||*stack.last().unwrap())};
        if was_foreign && document.nodes[parent].namespace != Namespace::UnknownForeign {
            uncertain_foreign_recovery = true;
        }
        let node = document.nodes.len();
        let foreign_root = if !native_foreign { None } else {
            match tag.name.as_str() { "svg" => Some(Namespace::Svg), "math" => Some(Namespace::Other), _ => None }
        };
        let enters_svg = tag.name == "svg" && checked_svg && !uncertain_foreign_recovery &&
            (parent == 0 || document.nodes[parent].namespace == Namespace::Html);
        let svg_empty = tag.self_closing && (foreign_root.is_some()
            || (enters_svg || svg.root.is_some()) && svg_namespace::shape_element(&tag.name));
        if enters_svg {
            svg.root = Some(node);
        }
        let html_raw = (matches!(tag.name.as_str(), "iframe" | "xmp" | "noembed" | "noframes")
            || tag.name == "noscript" && scripting)
            && !uncertain_foreign_recovery && svg.root.is_none()
            && (native_foreign || matches!(document.nodes[parent].namespace, Namespace::None | Namespace::Html));
        let raw = html_raw || !svg_empty && matches!(tag.name.as_str(), "script" | "style" | "title" | "textarea");
        // These legacy metadata starts immediately close in checked native HTML.
        let fragment_legacy_void = checked && !uncertain_foreign_recovery
            && matches!(tag.name.as_str(), "basefont" | "bgsound")
            && (parent == 0 || document.nodes[parent].namespace == Namespace::Html);
        let void = is_void(&tag.name) || fragment_legacy_void
            || structure.is_some() && matches!(tag.name.as_str(),"basefont"|"bgsound"|"frame");
        let nesting_full = !raw && !void && !svg_empty && stack.len() == MAX_DEPTH;
        if document.nodes.len() == node_limit || nesting_full {
            if checked { return Err("HTML fragment node/depth limit reached.".into()); }
            if fail_on_capacity {
                return Err(if nesting_full {
                    format!("HTML document nesting limit reached ({MAX_DEPTH} open nodes).")
                } else {
                    node_limit_error()
                });
            }
            break;
        }
        if matches!(tag.name.as_str(), "script" | "style" | "link") && tag.duplicate_attributes {
            document.nonce_unsafe_nodes.insert(node);
        }
        let slot=document.nodes[parent].children.len();
        if foster {tables.link_before_table(&mut document,node)?;} else {document.nodes[parent].children.push(node);}
        document.nodes.push(if let Some(namespace) = foreign_root {
            Node { kind: foreign_content::element(&mut tag, namespace)?, namespace, children: Vec::new() }
        } else { Node {
            namespace: if uncertain_foreign_recovery
                || matches!(tag.name.as_str(), "svg" | "math")
                || document.nodes[parent].namespace == Namespace::UnknownForeign
            { Namespace::UnknownForeign } else { Namespace::Html },
            kind: NodeKind::Element {expanded_name:Vec::new(),
                tag: tag.name.clone(),
                id: tag.id,
                href: tag.href,
                attrs: tag.attrs.into_iter().map(|(name, value)| Attribute::unqualified(name, value)).collect(),
            },
            children: Vec::new(),
        } });

        if track_details_groups && !has_open_named_details && document.is_details(node) {
            has_open_named_details = document.dom_attr(node, "open").is_some()
                && document.dom_attr(node, "name").is_some_and(|name| !name.is_empty());
        }
        formatting.topology.linked(node,parent)?;
        if raw {
            let check = loaded.map(|tree| tree.check_cancel);
            let native_script = tag.name == "script" && document.nodes[node].namespace == Namespace::Html;
            let (content_end, after_end_tag) = if native_script {
                match script_data::end(input, position, check)? {
                    Some(opening) => text_end_tag(input, opening, &tag.name, checked, true, check)?,
                    None => (input.len(), input.len()),
                }
            } else { raw_text_end_mode(input, position, &tag.name, checked, check)? };
            if checked && !native_script && tag.name == "script" && input[position..content_end].contains("<!--") {
                return Err("HTML fragment foreign escaped script-data tokenization is not implemented.".into());
            }
            if matches!(tag.name.as_str(), "title" | "textarea") {
                // RCDATA recognizes only its own end tag as markup. Decode
                // entities after finding that tag so '&lt;/textarea&gt;' stays
                // text rather than prematurely closing the element.
                let mut content =
                    named_references::decode(&input[position..content_end], false, check)?.replace('\0', "\u{fffd}");
                if tag.name == "textarea" && content.starts_with('\n') {
                    content.remove(0);
                }
                if tag.name == "title" && !title_seen && document.nodes[node].namespace == Namespace::Html {
                    title_seen = true;
                    // Keep a useful window title even when the source spans lines.
                    document.title = content
                        .split_ascii_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ");
                }
                if !append_text_value(&mut document, node, content, node_limit)? {
                    if fail_on_capacity { return Err(node_limit_error()); }
                    break;
                }
            } else if html_raw || document.nodes[node].namespace == Namespace::Html {
                let content = html_raw_text(&input[position..content_end], check)?;
                if !append_text_value(&mut document, node, content, node_limit)? {
                    if fail_on_capacity { return Err(node_limit_error()); }
                    break;
                }
            } else if matches!(tag.name.as_str(), "style" | "script")
                && !append_text_value(&mut document, node, input[position..content_end].to_owned(), node_limit)?
            {
                if fail_on_capacity { return Err(node_limit_error()); }
                break;
            }
            position = after_end_tag;
        } else if svg_empty {
            if svg.root == Some(node) {
                svg_namespace::publish(&mut document.nodes[node..]);
                svg.root = None;
            }
        } else if !void {
            // A trailing slash does not close a non-void HTML element.
            if structure.is_some() && tag.name=="table" && document.nodes[node].namespace==Namespace::Html {
                tables.opened(node,parent,slot,stack.len())?;
            }
            stack.push(node);
            if tag.name == "template" && document.nodes[node].namespace == Namespace::Html {
                initial_templates.opened(node, &stack)?;
            }
            if checked && tag.name == "table" { fragment_table = Some(node); }
            // PLAINTEXT changes tokenization, not the tree insertion mode.
            // Its remaining character tokens still reconstruct formatting and
            // follow the existing table/ordinary character insertion paths.
            if native_plaintext { plaintext = true; }
            if fail_on_capacity && document.nodes[node].namespace==Namespace::Html {formatting.opened(&document,&stack,node)?;}
            if checked && tag.name == "pre"
                || native_preformatted && document.nodes[node].namespace == Namespace::Html {
                ignore_initial_lf = Some(node);
            }
            if close_inserted_paragraph { stack.pop(); }
        }
    }

    if fragment_table.is_some() { return Err(fragment_table_error()); }
    if let Some(start)=&mut structure {tables.flush(&mut document,&mut stack,&mut formatting,node_limit)?;start.finish(&mut document,&mut stack,node_limit)?;}
    formatting.topology.finish(&mut document,checked,formatting_limits.check_cancel)?;
    if has_open_named_details {
        document.enforce_initial_details_groups(scripting, formatting_limits.check_cancel)?;
    }
    if checked_svg && svg.root.is_some() { return Err("Template SVG requires an explicit close.".into()); }
    if checked { document.scripting_enabled = scripting; }
    if let Some(loaded) = loaded { (loaded.check_cancel)()?; }
    Ok(document)
}

fn fragment_table_error() -> String {
    "HTML fragment tables require ordinary flow, supported non-element content and an immediately matching end tag.".into()
}

// Keep the finite table path in ordinary flow. The main token loop retains
// its real whitespace and markup leaves, and requires a clean explicit close.
fn checked_fragment_table_start(open: &Tag, stack: &[usize], document: &Document) -> Result<(), String> {
    let flow = stack.iter().all(|&node| matches!(&document.nodes[node].kind,
        NodeKind::Element { tag, .. } if matches!(tag.as_str(),
            "body" | "main" | "div" | "section" | "article" | "header" | "footer" | "aside" | "nav" |
            "blockquote" | "figure" | "figcaption" | "ul" | "ol" | "li" | "dl" | "dt" | "dd")));
    if flow && open.clean_syntax && !open.closing && !open.self_closing { Ok(()) }
    else { Err(fragment_table_error()) }
}

// This finite conventional select slice follows the current in-body select,
// option and optgroup rules where the existing stack is sufficient. It does
// not claim customizable-select content or unsupported parser recovery.
// Validate before the generic stack can pop an unrelated ancestor or publish
// any result. Unchecked full-document parsing deliberately keeps its policy.
fn checked_select_tag(stack: &[usize], document: &Document, incoming: &str, closing: bool) -> Result<(), String> {
    let name = |node: usize| match &document.nodes[node].kind {
        NodeKind::Element { tag, .. } => tag.as_str(),
        _ => "",
    };
    let context = name(0);
    let select = stack.iter().position(|&node| name(node) == "select");
    let active = select.is_some() || matches!(context, "optgroup" | "option");
    let unsupported = || "HTML fragment nonconventional select recovery is not implemented.".to_owned();
    if !active {
        let group = stack.iter().any(|&node| name(node) == "optgroup");
        let current = *stack.last().unwrap();
        // Outside SELECT, a group start can close only the current group.
        // Refuse intervening ancestors before the shared implied-end helper
        // could pop them. Explicit balanced passive children remain ordinary.
        return match (incoming, closing) {
            ("optgroup", false) if !group || name(current) == "optgroup" => Ok(()),
            ("optgroup", true) if current != 0 && name(current) == "optgroup" => Ok(()),
            // A SELECT nested in an outside group needs its own scope recovery;
            // do not expose an outer group to the conventional SELECT branch.
            ("select", false) if !group => Ok(()),
            ("select" | "option" | "optgroup", _) => Err(unsupported()),
            _ => Ok(()),
        };
    }
    // A conventional option fragment can contain character data only in this
    // slice. Rich option content remains explicitly unsupported.
    if context == "option" { return Err(unsupported()); }
    let current = *stack.last().unwrap();
    match (incoming, closing) {
        ("hr", false) if select.is_some_and(|position| position > 0) => Ok(()),
        ("select", false) => Err(unsupported()), // Nested select needs recovery.
        ("select", true) if select.is_some_and(|position| position > 0) => Ok(()),
        ("option", false) => Ok(()), // close_implied pops the prior option.
        ("option", true) if current != 0 && name(current) == "option" => Ok(()),
        ("optgroup", false) if context != "optgroup" => Ok(()),
        ("optgroup", true) if stack.iter().skip(1).any(|&node| name(node) == "optgroup") => Ok(()),
        _ => Err(unsupported()),
    }
}

fn fragment_formatting(name: &str) -> bool {
    matches!(name, "a" | "b" | "i" | "em" | "strong" | "u" | "small" | "big" | "code" | "font" | "nobr" | "s" | "strike" | "tt")
}

fn append_markup_leaf(document:&mut Document,parent:usize,kind:NodeKind)->Result<(),String>{
    document.nodes.try_reserve(1).map_err(|_|"Cannot reserve native markup leaf.")?;
    document.nodes[parent].children.try_reserve(1).map_err(|_|"Cannot reserve markup leaf child link.")?;
    let node=document.nodes.len();
    document.nodes.push(Node{kind,namespace:Namespace::None,children:Vec::new()});
    document.nodes[parent].children.push(node);
    Ok(())
}

fn append_text(document: &mut Document, parent: usize, source: &str, node_limit: usize) -> Result<bool,String> {
    append_text_value(document, parent, named_references::decode(source, false, None)?, node_limit)
}

fn append_text_value(document: &mut Document, parent: usize, text: String, node_limit: usize) -> Result<bool,String> {
    if text.is_empty() {
        return Ok(true);
    }
    if let Some(&last) = document.nodes[parent].children.last() {
        if let NodeKind::Text(previous) = &mut document.nodes[last].kind {
            previous.append_parser_scalar(&text)?;
            return Ok(true);
        }
    }
    if document.nodes.len() == node_limit {
        return Ok(false);
    }
    let node = document.nodes.len();
    document.nodes[parent].children.push(node);
    document.nodes.push(Node {
        kind: NodeKind::Text(text.into()),
        children: Vec::new(),
        namespace: Namespace::None,
    });
    Ok(true)
}

struct Tag {
    name: String,
    id: Option<String>,
    href: Option<String>,
    attrs: Vec<(String, String)>,
    closing: bool,
    self_closing: bool,
    clean_syntax: bool,
    end: usize,
    duplicate_attributes: bool,
}

enum TagToken {
    Complete(Tag),
    Incomplete,
    NotATag,
    Unsupported(&'static str),
}

fn tag_space(byte: u8, _checked: bool) -> bool {
    tag_tokens::space(byte)
}

fn read_tag_mode(input: &str, start: usize, checked: bool, check: Option<&dyn Fn() -> Result<(), String>>) -> Result<TagToken, String> {
    tag_tokens::read(input, start, checked, check)
}

fn find_generic_end(stack: &[usize], document: &Document, incoming: &str, floor: usize) -> Option<usize> {
    for index in (floor + 1..stack.len()).rev() {
        let node = &document.nodes[stack[index]];
        if foreign_content::boundary(document, stack[index]) { return None; }
        if node.namespace != Namespace::Html { continue; }
        let NodeKind::Element { tag, .. } = &node.kind else { return None; };
        if tag == incoming { return Some(index); }
        if active_formatting::special_html(tag) { return None; }
    }
    None
}

fn close_scoped_end(stack: &mut Vec<usize>, document: &Document, incoming: &str) -> bool {
    let heading = |name: &str| matches!(name, "h1" | "h2" | "h3" | "h4" | "h5" | "h6");
    let any_heading = heading(incoming);
    // The ordinary in-body end group also uses exact-target ordinary scope.
    // FORM and marker-clearing APPLET/MARQUEE/OBJECT ends stay separate.
    if !any_heading && !matches!(incoming, "li" | "dd" | "dt"
        | "address" | "article" | "aside" | "blockquote" | "button" | "center"
        | "details" | "dialog" | "dir" | "div" | "dl" | "fieldset" | "figcaption"
        | "figure" | "footer" | "header" | "hgroup" | "listing" | "main" | "menu"
        | "nav" | "ol" | "pre" | "search" | "section" | "select" | "summary" | "ul") {
        return false;
    }
    // These end rules use ordinary scope, with UL/OL added only for LI.
    // The context at index zero is not an element inserted by this parse.
    for index in (1..stack.len()).rev() {
        let node = stack[index];
        let name = match &document.nodes[node].kind {
            NodeKind::Element { tag, .. } => tag.as_str(),
            _ => continue,
        };
        if document.nodes[node].namespace == Namespace::Html
            && if any_heading { heading(name) } else { name == incoming } {
            // Popping through the target also removes its implied end tags;
            // existing nodes and active formatting entries retain identity.
            stack.truncate(index);
            return true;
        }
        if active_formatting::scope_boundary(document, node)
            || incoming == "li" && matches!(name, "ul" | "ol") && document.nodes[node].namespace == Namespace::Html {
            return true;
        }
    }
    // A recognized end with no in-scope target is ignored, without falling
    // through to generic name matching across an HTML scope boundary.
    true
}

fn close_ruby_annotation_start(stack: &mut Vec<usize>, document: &Document, incoming: &str) {
    let except_rtc = match incoming {
        "rb" | "rtc" => false,
        "rp" | "rt" => true,
        _ => return,
    };
    // Only an actual HTML RUBY in ordinary scope enables implied ends.
    // The synthetic fragment context at index zero is never a target.
    let mut ruby_in_scope = false;
    for &node in stack.iter().skip(1).rev() {
        if document.nodes[node].namespace == Namespace::Html
            && matches!(&document.nodes[node].kind, NodeKind::Element { tag, .. } if tag == "ruby") {
            ruby_in_scope = true;
            break;
        }
        if active_formatting::scope_boundary(document, node) { return; }
    }
    if !ruby_in_scope { return; }
    // Generate implied ends from the current node only. A nonmember stops
    // recovery even when another annotation remains open below it.
    while stack.len() > 1 {
        let node = &document.nodes[*stack.last().unwrap()];
        if node.namespace != Namespace::Html { break; }
        let NodeKind::Element { tag, .. } = &node.kind else { break; };
        if !matches!(tag.as_str(), "dd" | "dt" | "li" | "optgroup" | "option" | "p" | "rb" | "rp" | "rt" | "rtc")
            || except_rtc && tag == "rtc" { break; }
        stack.pop();
    }
}

// HR generates implied ends only behind an actual SELECT in ordinary scope.
// A synthetic fragment context is not an open element and cannot enable this.
fn close_select_implied_for_hr(stack: &mut Vec<usize>, document: &Document) {
    let mut select_in_scope = false;
    for &index in stack.iter().skip(1).rev() {
        let node = &document.nodes[index];
        if node.namespace == Namespace::Html
            && matches!(&node.kind, NodeKind::Element { tag, .. } if tag == "select") {
            select_in_scope = true;
            break;
        }
        if active_formatting::scope_boundary(document, index) { return; }
    }
    if !select_in_scope { return; }
    while stack.len() > 1 {
        let node = &document.nodes[*stack.last().unwrap()];
        if node.namespace != Namespace::Html { break; }
        let NodeKind::Element { tag, .. } = &node.kind else { break; };
        if !matches!(tag.as_str(), "dd" | "dt" | "li" | "optgroup" | "option" | "p" | "rb" | "rp" | "rt" | "rtc") { break; }
        stack.pop();
    }
}

fn close_implied(stack: &mut Vec<usize>, document: &Document, incoming: &str) {
    match incoming {
        "dt" | "dd" => close_prior_list_item(stack, document, &["dt", "dd"]),
        "li" => close_prior_list_item(stack, document, &["li"]),
        _ => {}
    }
    if matches!(
        incoming,
        "address"
            | "aside"
            | "details"
            | "dialog"
            | "dir"
            | "dl"
            | "dt"
            | "dd"
            | "fieldset"
            | "figcaption"
            | "figure"
            | "hgroup"
            | "menu"
            | "nav"
            | "search"
            | "summary"
            | "p"
            | "div"
            | "center"
            | "table"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "ul"
            | "ol"
            | "li"
            | "section"
            | "article"
            | "header"
            | "footer"
            | "main"
            | "blockquote"
            | "pre"
            | "plaintext"
            | "hr"
    ) {
        close_paragraph_in_button_scope(stack, document);
    }
    if incoming == "hr" { close_select_implied_for_hr(stack, document); }
    // A heading start examines only the current node after paragraph closure.
    // Older headings behind any other current node remain open.
    let heading = |name: &str| matches!(name, "h1" | "h2" | "h3" | "h4" | "h5" | "h6");
    if heading(incoming) && stack.len() > 1 {
        let current = &document.nodes[*stack.last().unwrap()];
        if current.namespace == Namespace::Html
            && matches!(&current.kind, NodeKind::Element { tag, .. } if heading(tag)) {
            stack.pop();
        }
    }
    if matches!(incoming, "option" | "optgroup") {
        close_in_scope(
            stack,
            document,
            "option",
            &["select", "datalist", "optgroup", "html"],
        );
    }
    if incoming == "optgroup" {
        close_in_scope(stack, document, "optgroup", &["select", "datalist", "html"]);
    }
    if matches!(incoming, "td" | "th" | "tr" | "thead" | "tbody" | "tfoot") {
        close_in_scope(stack, document, "td", &["tr", "table", "html"]);
        close_in_scope(stack, document, "th", &["tr", "table", "html"]);
    }
    if matches!(incoming, "tr" | "thead" | "tbody" | "tfoot") {
        close_in_scope(stack, document, "tr", &["table", "html"]);
    }
    if matches!(incoming, "thead" | "tbody" | "tfoot") {
        for tag in ["thead", "tbody", "tfoot"] {
            close_in_scope(stack, document, tag, &["table", "html"]);
        }
    }
}

// List starts look for their own matching item before testing special nodes.
// Truncation changes only the open stack; native children and formatting
// entries remain available for the normal insertion/reconstruction paths.
fn close_prior_list_item(stack: &mut Vec<usize>, document: &Document, targets: &[&str]) {
    for position in (1..stack.len()).rev() {
        let node = &document.nodes[stack[position]];
        if foreign_content::boundary(document, stack[position]) { return; }
        if node.namespace != Namespace::Html { continue; }
        let NodeKind::Element { tag, .. } = &node.kind else { return; };
        if targets.contains(&tag.as_str()) {
            stack.truncate(position);
            return;
        }
        if active_formatting::special_html(tag) && !matches!(tag.as_str(), "address" | "div" | "p") {
            return;
        }
    }
}

// https://html.spec.whatwg.org/multipage/parsing.html#has-an-element-in-button-scope
fn close_paragraph_in_button_scope(stack: &mut Vec<usize>, document: &Document) -> bool {
    for position in (1..stack.len()).rev() {
        let node = &document.nodes[stack[position]];
        if foreign_content::boundary(document, stack[position]) { return false; }
        if node.namespace != Namespace::Html { continue; }
        let NodeKind::Element { tag, .. } = &node.kind else { return false; };
        if tag == "p" {
            stack.truncate(position);
            return true;
        }
        if matches!(tag.as_str(), "applet" | "caption" | "html" | "table" | "td" | "th"
            | "marquee" | "object" | "select" | "template" | "button") {
            return false;
        }
    }
    false
}

fn close_in_scope(stack: &mut Vec<usize>, document: &Document, target: &str, barriers: &[&str]) {
    for position in (1..stack.len()).rev() {
        if foreign_content::boundary(document, stack[position]) { return; }
        if document.nodes[stack[position]].namespace != Namespace::Html { continue; }
        if let NodeKind::Element { tag, .. } = &document.nodes[stack[position]].kind {
            if tag == target {
                stack.truncate(position);
                return;
            }
            if tag == "template" || barriers.contains(&tag.as_str()) {
                return;
            }
        }
    }
}

const RAW_TEXT_CHECK_BYTES: usize = 16 * 1024;

fn html_raw_text(input: &str, check: Option<&dyn Fn() -> Result<(), String>>) -> Result<String, String> {
    let mut bytes = input.len();
    for chunk in input.as_bytes().chunks(RAW_TEXT_CHECK_BYTES) {
        if let Some(check) = check { check()?; }
        let zeros = chunk.iter().filter(|&&byte| byte == 0).count();
        bytes = bytes.checked_add(2 * zeros).ok_or("HTML raw text size overflow.")?;
    }
    let mut output = String::new();
    output.try_reserve_exact(bytes).map_err(|_| "Cannot reserve HTML raw text.")?;
    let mut remaining = input;
    while !remaining.is_empty() {
        if let Some(check) = check { check()?; }
        let end = remaining.floor_char_boundary(remaining.len().min(RAW_TEXT_CHECK_BYTES));
        let (chunk, rest) = remaining.split_at(end);
        for (i, part) in chunk.split('\0').enumerate() {
            if i != 0 { output.push('\u{fffd}'); }
            output.push_str(part);
        }
        remaining = rest;
    }
    Ok(output)
}

fn raw_text_end_mode(input: &str, start: usize, name: &str, checked: bool,
    check: Option<&dyn Fn() -> Result<(), String>>) -> Result<(usize, usize), String> {
    let bytes = input.as_bytes();
    let mut position = start;
    let mut next_check = position;
    while position < bytes.len() {
        if position >= next_check {
            if let Some(check) = check { check()?; }
            next_check = position.saturating_add(RAW_TEXT_CHECK_BYTES);
        }
        let end = next_check.min(bytes.len());
        let Some(offset) = bytes[position..end].iter().position(|&b| b == b'<') else {
            position = end;
            continue;
        };
        let opening = position + offset;
        let name_start = opening + 2;
        let name_end = name_start + name.len();
        if bytes.get(opening + 1) == Some(&b'/')
            && bytes
                .get(name_start..name_end)
                .is_some_and(|candidate| candidate.eq_ignore_ascii_case(name.as_bytes()))
            && bytes
                .get(name_end)
                .is_some_and(|byte| tag_space(*byte, checked) || matches!(byte, b'/' | b'>'))
        {
            return text_end_tag(input, opening, name, checked, false, check);
        }
        position = opening + 1;
    }
    if checked && name == "textarea" {
        return Err("HTML fragment TEXTAREA requires a complete matching end tag.".into());
    }
    Ok((input.len(), input.len()))
}

fn text_end_tag(input: &str, opening: usize, name: &str, checked: bool, native_script: bool,
    check: Option<&dyn Fn() -> Result<(), String>>) -> Result<(usize, usize), String> {
    // Script end-token attributes have no activation or fragment authority.
    // Apply ordinary token recovery while retaining the surrounding fragment's
    // NULL, context and native-resource checks.
    match read_tag_mode(input, opening, checked && !native_script, check)? {
        TagToken::Complete(tag) if checked && name == "textarea"
            && (!tag.clean_syntax || tag.self_closing || !tag.attrs.is_empty()) =>
            Err("HTML fragment TEXTAREA end-tag recovery is not implemented.".into()),
        TagToken::Complete(tag) => Ok((opening, tag.end)),
        // Once the appropriate name and a delimiter have been consumed, EOF
        // discards the incomplete tag; it does not emit its buffered spelling.
        TagToken::Incomplete if !checked || native_script => Ok((opening, input.len())),
        _ if checked => Err("HTML fragment raw-text end-tag recovery is not implemented.".into()),
        _ => Ok((input.len(), input.len())),
    }
}

pub(crate) fn is_void(name: &str) -> bool {
    matches!(
        name,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

#[cfg(test)]
fn decode_entities(input: &str) -> String {
    named_references::decode(input, false, None).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_raw_text_elements_keep_one_literal_child_until_their_own_end_tag() {
        for tag in ["iframe", "xmp", "noembed", "noframes"] {
            let body = format!("<b data-q='x'>é&amp;</b></{tag}more>\r\n\0tail");
            let source = format!("<{tag}>{body}</{} ><p>after</p>", tag.to_ascii_uppercase());
            let doc = parse_loaded_document(&source, &|| Ok(())).unwrap();
            let html=doc.nodes[0].children[0];
            let head=doc.nodes[html].children[0];let body_node=doc.nodes[html].children[1];
            let parent=if tag=="noframes" {head}else{body_node};
            let root=doc.nodes[parent].children[0];
            assert!(matches!(&doc.nodes[root].kind,NodeKind::Element{tag:name,..} if name==tag));
            let [child] = doc.nodes[root].children.as_slice() else { panic!("expected one {tag} text child") };
            let expected = body.replace("\r\n", "\n").replace('\0', "\u{fffd}");
            assert!(matches!(&doc.nodes[*child].kind, NodeKind::Text(data) if data == &expected));
            let tail = *doc.nodes[body_node].children.last().unwrap();
            assert!(matches!(&doc.nodes[tail].kind, NodeKind::Element { tag, .. } if tag == "p"));
            assert!(parse(&format!("<{tag}></{tag}>")).nodes[1].children.is_empty());
            let unfinished = parse(&format!("<{tag}>literal <i> and &amp;"));
            assert!(matches!(&unfinished.nodes[unfinished.nodes[1].children[0]].kind,
                NodeKind::Text(data) if data == "literal <i> and &amp;"));
        }
        let foreign = parse("<math><iframe><b>foreign</b></iframe></math>");
        // In MathML the name has no raw text state, so B leaves the subtree.
        for (name, namespace) in [("iframe", Namespace::Other), ("b", Namespace::Html)] {
            let node = foreign.nodes.iter().find(|n| matches!(&n.kind, NodeKind::Element { tag, .. } if tag == name)).unwrap();
            assert_eq!(node.namespace, namespace, "{name}");
        }
    }

    #[test]
    fn html_raw_text_limits_and_cancellation_return_before_document_commit() {
        let text = format!("<iframe>{}</iframe>", "x".repeat(100_000));
        let calls = std::cell::Cell::new(0);
        let error = parse_loaded_document(&text, &|| {
            calls.set(calls.get() + 1);
            if calls.get() >= 4 { Err("cancel raw text".into()) } else { Ok(()) }
        }).unwrap_err();
        assert!(error.contains("cancel raw text"));
        let limit = LoadedTree { nodes: 2, check_cancel: &|| Ok(()) };
        assert!(parse_internal("<iframe>x</iframe>", None, false, Some(limit), None).is_err());
        let fresh = parse_loaded_document("<iframe>x</iframe>", &|| Ok(())).unwrap();
        assert_eq!(fresh.nodes.len(), 6);
        assert_eq!(parse_internal("<iframe>x</iframe>",None,false,Some(LoadedTree{nodes:5,check_cancel:&||Ok(())}),None).unwrap_err(),"HTML document node limit reached (5 nodes).");
    }

    #[test]
    fn default_namespace_parser_provenance_is_exact_across_foreign_recovery() {
        for markup in [
            "<html><svg><g id=x></html><p id=after>unknown</p>",
            "<p><svg><g id=x><div id=after>implied escape</div>",
        ] {
            let doc = parse(markup);
            for (id, namespace) in [("x", Namespace::Svg), ("after", Namespace::Html)] {
                let node = (0..doc.nodes.len()).find(|&n| doc.attr(n, "id") == Some(id)).unwrap();
                assert_eq!(doc.nodes[node].namespace, namespace, "{markup}");
            }
        }
        let doc = parse("<div id=html xmlns='urn:other'></div><math><mi id=m>x</mi></math><p id=after>known</p>");
        for (id, namespace) in [("html", Namespace::Html), ("m", Namespace::Other), ("after", Namespace::Html)] {
            let node = (0..doc.nodes.len()).find(|&n| doc.attr(n, "id") == Some(id)).unwrap();
            assert_eq!(doc.nodes[node].namespace, namespace);
        }
        assert!(doc.nodes.iter().filter(|n| matches!(n.kind, NodeKind::Text(_))).all(|n| n.namespace == Namespace::None));
    }

    fn text(document: &Document) -> String {
        document
            .nodes
            .iter()
            .filter_map(|node| match &node.kind {
                NodeKind::Text(text) => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn duplicate_attributes_keep_script_and_stylesheet_nonce_evidence() {
        let doc = parse("<link id=l rel=stylesheet nonce=first NONCE=second href=x.css><style id=s nonce=first nonce=second>p{color:red}</style><script id=j nonce=first nonce=second></script><link id=good rel=stylesheet nonce=only href=y.css>");
        for id in ["l", "s", "j", "good"] {
            let node = doc
                .nodes
                .iter()
                .enumerate()
                .find_map(|(node, _)| (doc.attr(node, "id") == Some(id)).then_some(node))
                .unwrap();
            assert_eq!(
                doc.attr(node, "nonce"),
                Some(if id == "good" { "only" } else { "first" })
            );
            assert_eq!(doc.nonce_unsafe_nodes.contains(&node), id != "good");
        }
    }

    #[test]
    fn omitted_table_cell_and_row_end_tags_keep_sibling_cells() {
        let doc = parse("<table><tr><td>A<th>B<tr><td>C<td><table><tr><td>N<td>Z</table><tbody><tr><td>D<td>E</table>");
        let rows: Vec<_> = doc
            .nodes
            .iter()
            .filter(|node| matches!(&node.kind, NodeKind::Element {tag,..} if tag == "tr"))
            .collect();
        assert_eq!(rows.len(), 4);
        for row in rows {
            let cells = row.children.iter().filter(|&&child| matches!(&doc.nodes[child].kind, NodeKind::Element {tag,..} if tag == "td" || tag == "th")).count();
            assert_eq!(cells, 2);
        }
        assert_eq!(text(&doc), "ABCNZDE");
    }

    #[test]
    fn keeps_structure_attributes_title_and_unicode() {
        let document = parse(
            "<html><head><title>  Fish &amp; Chips\n</title></head><body>\
             <H1 ID='hello' id='ignored'>Hello</H1>\
             <p><a HREF='next.html?a=1&amp;b=2'>café &#x1F642;</a><br>tail</p>\
             </body></html>",
        );
        assert_eq!(document.title, "Fish & Chips");
        let link = document
            .nodes
            .iter()
            .find(|node| {
                matches!(
                    &node.kind, NodeKind::Element { tag, .. } if tag == "a"
                )
            })
            .unwrap();
        assert!(
            matches!(&link.kind, NodeKind::Element { href: Some(href), .. }
            if href == "next.html?a=1&b=2")
        );
        assert!(matches!(&document.nodes[link.children[0]].kind,
            NodeKind::Text(value) if value == "café 🙂"));
        assert!(document.nodes.iter().any(|node| matches!(
            &node.kind, NodeKind::Element { tag, id: Some(id), .. }
                if tag == "h1" && id == "hello"
        )));
    }

    #[test]
    fn retains_raw_css_and_scripts_without_parsing_markup_or_entities_inside_them() {
        let document = parse(
            "before<!-- hidden --><script>hidden </scripted><b>also hidden</b>\
             </ScRiPt><style>p::before { content: '&amp;'; }</style>after\
             <script>unterminated hidden",
        );
        assert_eq!(
            text(&document),
            "beforehidden </scripted><b>also hidden</b>p::before { content: '&amp;'; }afterunterminated hidden"
        );
    }

    #[test]
    fn retains_attributes_and_closes_paragraphs_and_list_items() {
        let document =
            parse("<p CLASS='one&#32;two' class='ignored' data-X='ok'>a<p>b<ul><li>c<li>d</ul>");
        let first = document.nodes[0].children[0];
        assert_eq!(document.attr(first, "class"), Some("one two"));
        assert_eq!(document.attr(first, "DATA-X"), Some("ok"));
        assert_eq!(document.attr(usize::MAX, "class"), None);
        assert_eq!(document.nodes[0].children.len(), 3);
        let list = document.nodes[0].children[2];
        assert_eq!(document.nodes[list].children.len(), 2);
    }

    #[test]
    fn omitted_option_and_group_end_tags_keep_select_choices_as_siblings() {
        let doc = parse("<select><option value=a>Alpha<option value=b>Beta<optgroup label=First><option>One<option>Two<optgroup label=Second disabled><option>Three</select><p>After</p>");
        let select = doc.nodes[0].children[0];
        let children = &doc.nodes[select].children;
        assert_eq!(children.len(), 4);
        assert_eq!(doc.attr(children[0], "value"), Some("a"));
        assert_eq!(doc.attr(children[1], "value"), Some("b"));
        assert_eq!(doc.attr(children[2], "label"), Some("First"));
        assert_eq!(doc.attr(children[3], "label"), Some("Second"));
        assert_eq!(doc.nodes[children[2]].children.len(), 2);
        assert_eq!(doc.nodes[children[3]].children.len(), 1);
        assert_eq!(doc.nodes[0].children.len(), 2);
        assert_eq!(text(&doc), "AlphaBetaOneTwoThreeAfter");

        let doc = parse("<select id=outer><option>Outer<select id=inner><option>Inner<option>Next</select></option></select>");
        let outer = doc.nodes[0].children[0];
        let option = doc.nodes[outer].children[0];
        let inner = doc.nodes[option].children[1];
        assert_eq!(doc.attr(inner, "id"), Some("inner"));
        assert_eq!(doc.nodes[inner].children.len(), 2);
    }

    #[test]
    fn recovers_predictably_and_decodes_only_supported_entities() {
        let document =
            parse("<p>2 < 3 &bogus; &#65; &#0; &#xD800; &lt;/p&gt;</wrong></p><div id='");
        assert_eq!(text(&document), "2 < 3 &bogus; A � � </p>");
        assert!(document.nodes.iter().all(|node| !matches!(
            &node.kind, NodeKind::Element { tag, .. } if tag == "div"
        )));
    }

    #[test]
    fn common_named_entities_keep_accents_punctuation_and_nonbreaking_spaces() {
        assert_eq!(
            decode_entities(
                "Im&aacute;genes &bull; B&uacute;squeda &copy; 2026 &reg; &trade; &euro;"
            ),
            "Imágenes • Búsqueda © 2026 ® ™ €"
        );
        assert_eq!(
            decode_entities(
                "&Aacute;&aacute; &Ccedil;&ccedil; &Ntilde;&ntilde; &OElig;&oelig; &Yuml;&yuml;"
            ),
            "Áá Çç Ññ Œœ Ÿÿ"
        );
        assert_eq!(
            decode_entities(
                "&ldquo;Caf&eacute;&rdquo;&nbsp;&ndash;&nbsp;&lsquo;ni&ntilde;o&rsquo;&hellip;"
            ),
            "“Café”\u{00a0}–\u{00a0}‘niño’…"
        );
        assert_eq!(
            decode_entities("&amp;lt; &unknown; &eAcute;"),
            "&lt; &unknown; &eAcute;"
        );
    }

    #[test]
    fn legacy_names_use_longest_matching_and_attribute_ambiguity_rules() {
        assert_eq!(
            decode_entities("&copycat &notit; &notin; &amp=1 &apos &trade"),
            "©cat ¬it; ∉ &=1 &apos &trade"
        );
        let document =
            parse("<a href='?a=1&copy=2&reg3&copy;=4&copy!' title='&AMP &quot;'>Link</a>");
        let link = document.nodes[0].children[0];
        assert_eq!(document.attr(link, "href"), Some("?a=1&copy=2&reg3©=4©!"));
        assert_eq!(document.attr(link, "title"), Some("& \""));
    }

    #[test]
    fn numeric_references_replace_invalid_scalars_and_apply_html_c1_corrections() {
        assert_eq!(
            decode_entities("&#0; &#xD800; &#x110000; &#128; &#x91; &#x92; &#x9f;"),
            "� � � € ‘ ’ Ÿ"
        );
        assert_eq!(
            decode_entities("&#x81; &#xFFFF; &#x1F642;"),
            "\u{81} \u{ffff} 🙂"
        );
        assert_eq!(
            decode_entities("&#65tail &#x41; &#x; &#; &#-1;"),
            "Atail A &#x; &#; &#-1;"
        );
        assert_eq!(
            decode_entities(&format!("&#{};end", "9".repeat(8_000))),
            "�end"
        );
        assert_eq!(decode_entities("&#13;&#10;"), "\r\n");
    }

    #[test]
    fn textarea_is_rcdata_and_ignores_only_its_first_line_feed() {
        let document = parse("<title> T &copy;\r\n one </title><textarea name='q'>\r\nIm&aacute;genes\r\n<b>literal</b> &lt;/textarea&gt; </textareaX>\0</TEXTAREA><p>after</p>");
        assert_eq!(document.title, "T © one");
        let textarea = document
            .nodes
            .iter()
            .find(|node| matches!(&node.kind, NodeKind::Element { tag, .. } if tag == "textarea"))
            .unwrap();
        assert_eq!(textarea.children.len(), 1);
        assert!(
            matches!(&document.nodes[textarea.children[0]].kind, NodeKind::Text(value) if value == "Imágenes\n<b>literal</b> </textarea> </textareaX>�")
        );
        assert!(!document
            .nodes
            .iter()
            .any(|node| matches!(&node.kind, NodeKind::Element { tag, .. } if tag == "b")));
        assert!(text(&document).ends_with("after"));
        let leading_reference = parse("<textarea>&#10;\nsecond line</textarea>");
        assert_eq!(text(&leading_reference), "\nsecond line");
    }

    #[test]
    fn limits_tree_size_and_nesting_without_recursion() {
        let deep = parse(&"<div>".repeat(MAX_DEPTH * 2));
        assert_eq!(deep.nodes.len(), MAX_DEPTH);
        let wide = parse(&"<br>".repeat(MAX_NODES * 2));
        assert_eq!(wide.nodes.len(), MAX_NODES);
        assert_eq!(wide.nodes[0].children.len(), MAX_NODES - 1);
    }

    #[test]
    fn loaded_document_keeps_the_tail_beyond_the_internal_node_bound() {
        let source = format!("{}<p id=tail>wide document</p>", "<br>".repeat(MAX_NODES));
        let doc = parse_loaded_document(&source, &|| Ok(())).unwrap();
        assert_eq!(doc.nodes.len(), MAX_NODES + 6);
        let html = doc.nodes[0].children[0];
        let body = doc.nodes[html].children[1];
        assert_eq!(doc.nodes[body].children.len(), MAX_NODES + 1);
        assert_eq!(doc.attr(*doc.nodes[body].children.last().unwrap(), "id"), Some("tail"));
    }

    #[test]
    fn loaded_document_reports_limits_and_cancellation_instead_of_returning_a_prefix() {
        let small = Some(LoadedTree { nodes: 3, check_cancel: &|| Ok(()) });
        assert_eq!(parse_internal("<br><br>", None, false, small, None).unwrap_err(),
            "HTML document node limit reached (3 nodes).");
        // The document, html, head and body take four genuine identities.
        let loaded = Some(LoadedTree { nodes: 6, check_cancel: &|| Ok(()) });
        assert_eq!(parse_internal("<br><br>", None, false, loaded, None).unwrap().nodes.len(), 6);
        for source in ["<br><br><br>", "<br><br>tail", "<br><textarea>tail</textarea>"] {
            assert_eq!(
                parse_internal(source, None, false, loaded, None).unwrap_err(),
                "HTML document node limit reached (6 nodes)."
            );
        }
        let deep = "<div>".repeat(MAX_DEPTH);
        assert!(parse_loaded_document(&deep, &|| Ok(())).unwrap_err()
            .starts_with("HTML document nesting limit reached"));

        let checks = std::cell::Cell::new(0);
        let wide = "<br>".repeat(512);
        let error = parse_loaded_document(&wide, &|| {
            checks.set(checks.get() + 1);
            if checks.get() == 3 { Err("Cancelled".into()) } else { Ok(()) }
        }).unwrap_err();
        assert_eq!(error, "Cancelled");
    }
}

#[cfg(test)]
#[path = "html_select_fragment_tests.rs"]
mod select_fragment_tests;

#[cfg(test)]
#[path = "html_fragment_doctype_tests.rs"]
mod fragment_doctype_tests;

#[cfg(test)]
#[path = "html_fragment_table_leaf_tests.rs"]
mod fragment_table_leaf_tests;

#[cfg(test)]
#[path = "html_list_start_tests.rs"]
mod list_start_tests;

#[cfg(test)]
#[path = "html_paragraph_closing_tests.rs"]
mod paragraph_closing_tests;

#[cfg(test)]
#[path = "html_heading_start_tests.rs"]
mod heading_start_tests;

#[cfg(test)]
#[path = "html_scoped_end_tests.rs"]
mod scoped_end_tests;

#[cfg(test)]
#[path = "html_stray_end_tests.rs"]
mod stray_end_tests;

#[cfg(test)]
#[path = "html_block_end_tests.rs"]
mod block_end_tests;

#[cfg(test)]
#[path = "html_block_end_table_metadata_tests.rs"]
mod block_end_table_metadata_tests;

#[cfg(test)]
#[path = "html_generic_end_tests.rs"]
mod generic_end_tests;

#[path = "html_comments.rs"]
mod comments;
#[cfg(test)]
#[path = "html_comment_tests.rs"]
mod comment_tests;

#[cfg(test)]
#[path = "html_bogus_comment_tests.rs"]
mod bogus_comment_tests;

#[cfg(test)]
#[path = "html_comment_scan_tests.rs"]
mod comment_scan_tests;

#[cfg(test)]
#[path="html_optgroup_fragment_tests.rs"]
mod optgroup_fragment_tests;

#[cfg(test)]
#[path="html_noscript_loader_context_tests.rs"]
mod noscript_loader_context_tests;

#[cfg(test)]
#[path="html_noscript_fragment_context_tests.rs"]
mod noscript_fragment_context_tests;

#[cfg(test)]
#[path="html_select_hr_construction_tests.rs"]
mod select_hr_construction_tests;
