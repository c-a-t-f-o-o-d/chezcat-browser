//! A small HTML subset parser. It builds an arena of nodes without recursion.
//!
//! Tree construction and foreign content remain partial. Named character
//! references use the complete pinned normative table. Tokens come from one
//! resumable tokenizer that follows
//! https://html.spec.whatwg.org/multipage/parsing.html#tokenization
//! An unfinished tag consumes the rest of the input. Loaded documents report
//! tree capacity exhaustion before commit. Small internal parses keep a prefix.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use crate::dom_string::DomString;

#[path = "html_named_references.rs"]
mod named_references;
#[path = "html_data_characters.rs"]
mod data_characters;
#[path = "html_tokenizer.rs"]
mod tokenizer;
#[path = "html_node_ids.rs"]
mod node_ids;
#[path = "html_node_store.rs"]
mod node_store;
pub(crate) use node_store::{Backing, Charge, NodeStore};
#[path = "html_construction_log.rs"]
mod construction_log;
pub(crate) use construction_log::Played;
#[path = "html_user_action.rs"]
pub(crate) mod user_action;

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
#[path = "html_details_groups.rs"]
mod details_groups;
#[path = "html_tree_builder.rs"]
mod tree_builder;
#[path = "html_surrogates.rs"]
mod surrogates;
pub(crate) use tree_builder::{content_list, left_out};
use tree_builder::empty_document;
pub(crate) use tree_builder::{FragmentContext, LiveParser};
#[cfg(test)]
#[path = "html_document_structure_tests.rs"]
mod document_structure_tests;
#[cfg(test)]
#[path = "html_table_construction_tests.rs"]
mod table_construction_tests;
#[cfg(test)]
#[path = "html_deep_tree_tests.rs"]
mod deep_tree_tests;
#[cfg(test)]
#[path = "html_tree_builder_tests.rs"]
mod tree_builder_tests;
#[cfg(test)]
#[path = "html_active_formatting_tests.rs"]
mod active_formatting_tests;
#[cfg(test)]
#[path="html_processing_instruction_tests.rs"]
mod processing_instruction_tests;
#[path="html_document_mode.rs"]
mod document_mode;
#[path = "xml.rs"]
pub(crate) mod xml;
#[path="html_element_names.rs"]
pub(crate) mod element_names;
pub(crate) use element_names::{ExpandedElementName,ElementNamespaceValue};

const MAX_NODES: usize = 20_000;
pub(crate) const MAX_LOADED_DOCUMENT_NODES: usize = 262_144;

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
    pub(crate) user_action: user_action::UserAction,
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
    pub nodes: NodeStore,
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
    /// Style elements that came with the page and lack a sheet that they import.
    pub(crate) styles_missing_imports: Vec<usize>,
    /// CSP nonceability needs duplicate-attribute evidence even though normal
    /// HTML attribute lookup keeps only the first occurrence.
    pub nonce_unsafe_nodes: HashSet<usize>,
    /// Connected STYLE elements without an associated sheet after their type
    /// or content security policy was checked. Their text remains in the DOM.
    pub(crate) withheld_inline_styles: HashSet<usize>,
    pub(crate) sheet_choice: crate::css::links::Choice,
    /// The language of the document if nothing in it names one.
    pub(crate) response_language: String,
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
    /// Clocks and given times of the drawings.
    pub(crate) svg_times: svg_time::Store,
}

#[path = "svg_time.rs"]
pub(crate) mod svg_time;

/// Whether a record is an SVG element that animates another one.
fn animation_record(kind: &NodeKind, namespace: Namespace) -> bool {
    namespace == Namespace::Svg && matches!(kind, NodeKind::Element { tag, .. } if crate::image::svg_animates(tag))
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
    /// The referrer policy that the document declares, if it does.
    pub(crate) fn referrer_policy(&self) -> Option<crate::http::script_referrer::Policy> {
        self.meta_referrer_policy.map(MetaReferrerPolicy::policy).or(self.response_referrer_policy)
    }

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
        self.nodes.get(node).is_some_and(|entry| inert_dom_tag(resource_name(entry), self.scripting_enabled)) && !self.ordinary_templates.contains(&node)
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
            self.nodes.add_attribute(node, Attribute::unqualified(name, String::new()), None, None)?;
            if let Some(peer) = peer { self.nodes.remove_attribute(peer, "open"); }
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
            if self.is_details(node) { self.nodes.remove_attribute(node, "open"); }
            Ok(())
        }
    }

    pub(crate) fn remove_hidden_until_found(&mut self, node: usize) {
        if self.is_hidden_until_found(node) { self.nodes.remove_attribute(node, "hidden"); }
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

    /// Whether the name of an element with this record is whole.
    pub(crate) fn is_known(self) -> bool { matches!(self, Self::Html | Self::Svg | Self::Other) }

    #[cfg(test)]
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

/// Parse built-in or preview markup. Markup with a document type or a document
/// tag becomes a complete document. Other markup is body content directly below
/// the root. A tree that reaches a limit keeps the part before it.
pub fn parse(input: &str) -> Document {
    tree_builder::build_plain(input).expect("Document parsing retains its bounded prefix behavior.")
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
    let mut document = tree_builder::build_document(input, tree_builder::Options { context: None, scripting,
        nodes: MAX_LOADED_DOCUMENT_NODES, strict: true, details: true, check: check_cancel })?;
    document.scripting_enabled = scripting;
    Ok(document)
}

/// Inert documents have a caller's node allowance and strict limits. The
/// returned index identifies the actual retained doctype node.
pub(crate) fn parse_inert_html(
    input: &str, nodes: usize, check_cancel: &dyn Fn() -> Result<(), String>,
) -> Result<(Document, Option<usize>), String> {
    tree_builder::build(input, tree_builder::Options { context: None, scripting: false, nodes, strict: true,
        details: false, check: check_cancel })
}

/// The same for markup that may have unpaired surrogates. Each node may use
/// `available` bytes for its exact text.
pub(crate) fn parse_inert_markup(
    input: crate::dom_string::DomStringRef<'_>, nodes: usize, available: usize, check_cancel: &dyn Fn() -> Result<(), String>,
) -> Result<(Document, Option<usize>), String> {
    match input {
        crate::dom_string::DomStringRef::Scalar(input) => parse_inert_html(input, nodes, check_cancel),
        crate::dom_string::DomStringRef::Raw(units) => {
            let source = surrogates::StandIns::new(units)?;
            let (mut document, doctype) = parse_inert_html(&source.text, nodes, check_cancel)?;
            source.put_back(&mut document, available)?;
            Ok((document, doctype))
        }
    }
}

/// Parse a fragment for an HTML element with this name.
pub(crate) fn parse_fragment(input: &str, context: &str, scripting: bool) -> Result<Document, String> {
    parse_contextual_fragment(input, FragmentContext::html(context), scripting)
}

/// Parse a fragment with the rules that its context element selects. The root
/// record holds the parsed children in place of the context.
pub(crate) fn parse_contextual_fragment(input: &str, context: FragmentContext<'_>, scripting: bool) -> Result<Document, String> {
    let (mut document, _) = tree_builder::build(input, tree_builder::Options { context: Some(context), scripting,
        nodes: MAX_NODES, strict: true, details: false, check: &|| Ok(()) })?;
    document.scripting_enabled = scripting;
    Ok(document)
}

/// The same for markup that may have unpaired surrogates. Each node may use
/// `available` bytes for its exact text.
pub(crate) fn parse_contextual_markup(
    input: crate::dom_string::DomStringRef<'_>, context: FragmentContext<'_>, scripting: bool, available: usize,
) -> Result<Document, String> {
    match input {
        crate::dom_string::DomStringRef::Scalar(input) => parse_contextual_fragment(input, context, scripting),
        crate::dom_string::DomStringRef::Raw(units) if context.namespace == Namespace::Html && contextual_text_context(context.name, scripting) =>
            parse_contextual_fragment_units(units, context.name, scripting, available),
        crate::dom_string::DomStringRef::Raw(units) => {
            let source = surrogates::StandIns::new(units)?;
            let mut document = parse_contextual_fragment(&source.text, context, scripting)?;
            source.put_back(&mut document, available)?;
            Ok(document)
        }
    }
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
            let decoded=literal_text(text.scalar()?,tokenizer::State::Rcdata,None)?;
            if decoded.capacity()>remaining{return Err("Decoded RCDATA storage allowance exhausted.".into());}
            DomString::from(decoded)
        };
        text=decoded;
    }
    tree_builder::text_fragment(context,scripting,text)
}

pub(crate) fn svg_dom_name(name:&str)->bool{svg_namespace::dom_name(name)}
pub(crate) fn svg_dom_attribute(tag:&str,name:&AttributeName,value:&str)->bool{svg_namespace::dom_attribute(tag,name,value)}
pub(crate) fn svg_dom_transfer(node:&Node)->bool{node.namespace==Namespace::Svg&&match &node.kind{NodeKind::Element{tag,attrs,..}=>svg_dom_name(tag)&&attrs.iter().all(|attr|svg_dom_attribute(tag,&attr.name,&attr.value)),_=>false}}

pub(crate) use foreign_content::{html_name, foreign_data, is_mathml, known_name, resource_name};
pub(crate) use crate::custom_element_name::valid as valid_custom_element_name;


/// The children of one node as short markup, for tests of tree shape.
#[cfg(test)]
fn shape(document: &Document, node: usize) -> String {
    document.nodes[node].children.iter().map(|&child| match &document.nodes[child].kind {
        NodeKind::Element { tag, .. } => format!("<{tag}>{}</{tag}>", shape(document, child)),
        NodeKind::Text(text) | NodeKind::Cdata(text) => text.render_projection().to_string(),
        NodeKind::Comment(text) => format!("<!--{text}-->"),
        NodeKind::ProcessingInstruction { target, data } => format!("<?{target} {data}>"),
        NodeKind::DocumentFragment | NodeKind::DocumentType(_) => panic!("Unexpected parsed node."),
    }).collect()
}

#[cfg(test)]
fn fragment_shape(source: &str, context: &str) -> String {
    let document = parse_fragment(source, context, true).unwrap_or_else(|error| panic!("{context}: {source}: {error}"));
    shape(&document, 0)
}

/// A node allowance and cancellation check for tests of one parse.
#[cfg(test)]
#[derive(Clone, Copy)]
struct LoadedTree<'a> { nodes: usize, check_cancel: &'a dyn Fn() -> Result<(), String> }

#[cfg(test)]
fn parse_internal(input: &str, context: Option<&str>, scripting: bool, loaded: Option<LoadedTree<'_>>,
    inert_doctype: Option<&mut Option<usize>>) -> Result<Document, String> {
    let loaded = loaded.expect("tests state their limits");
    let (mut document, doctype) = tree_builder::build(input, tree_builder::Options { context: context.map(FragmentContext::html),
        scripting, nodes: loaded.nodes, strict: true, details: context.is_none() && inert_doctype.is_none(), check: loaded.check_cancel })?;
    if let Some(found) = inert_doctype { *found = doctype; }
    if context.is_some() { document.scripting_enabled = scripting; }
    Ok(document)
}

struct Tag {
    name: String,
    id: Option<String>,
    href: Option<String>,
    attrs: Vec<(String, String)>,
    closing: bool,
    self_closing: bool,
    duplicate_attributes: bool,
    /// Where the tag ends in the source of the document, if it is all there.
    end: Option<usize>,
}

impl Tag {
    /// A start tag that the tree builder implies.
    fn bare(name: &str) -> Self {
        Self { name: name.into(), id: None, href: None, attrs: Vec::new(), closing: false, self_closing: false,
            duplicate_attributes: false, end: None }
    }
}

/// Read a whole fragment in a text state, where no end tag is appropriate.
fn literal_text(input: &str, state: tokenizer::State, check: Option<&dyn Fn() -> Result<(), String>>) -> Result<String, String> {
    let mut tokenizer = tokenizer::Tokenizer::new();
    tokenizer.set_state(state);
    if let Some(check) = check { check()?; }
    let mut content = String::new();
    while let tokenizer::Token::Characters(text) = tokenizer.next(input, true, false, check)? {
        if content.is_empty() { content = tokenizer::owned(text)?; continue; }
        content.try_reserve_exact(text.len()).map_err(|_| "Cannot reserve HTML element text.")?;
        content.push_str(&text);
    }
    Ok(content)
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
    literal_text(input, tokenizer::State::Rcdata, None).unwrap()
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
        // A nested start tag ends the open select, so later options follow it.
        assert_eq!(doc.nodes[option].children.len(), 1);
        assert_eq!(shape(&doc, 0), "<select><option>Outer</option></select><option>Inner</option><option>Next</option>");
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
    fn limits_tree_size_but_not_nesting_without_recursion() {
        let deep = parse(&"<div>".repeat(MAX_NODES * 2));
        assert_eq!(deep.nodes.len(), MAX_NODES);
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
        let deep = "<div>".repeat(1000);
        assert_eq!(parse_loaded_document(&deep, &|| Ok(())).unwrap().nodes.len(), 1004);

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
