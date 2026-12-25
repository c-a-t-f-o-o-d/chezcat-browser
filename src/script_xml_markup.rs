//! Nodes as XML text that keeps the namespace of every element and attribute.
//! https://w3c.github.io/DOM-Parsing/#xml-serialization
//!
//! The published steps can write a prefix that a nearer declaration or the
//! same start tag binds to another namespace. Here a prefix is only used where
//! it stands for the namespace of the name, and a generated one is new.
use super::*;
use crate::dom_string::DomStringRef;
use crate::html::{element_names::{self, NamespaceRef}, xml, Attribute, DocumentTypeData, Namespace};
use script_inner_html::{serializes_as_void, Markup};

const XML: &str = "http://www.w3.org/XML/1998/namespace";
const XMLNS: &str = "http://www.w3.org/2000/xmlns/";

/// A node of any document. Those of the page parser stay where they are.
pub(super) enum Held<'a> { Kept(&'a Node), Shared(Rc<Node>), Copied(Box<Node>) }

impl std::ops::Deref for Held<'_> {
    type Target = Node;

    fn deref(&self) -> &Node {
        match self { Self::Kept(node) => node, Self::Shared(node) => node, Self::Copied(node) => node }
    }
}

/// An element, a text, a comment, an instruction or a document type.
pub(super) fn held<'a>(doc: &'a Document, state: &mut State, handle: u32) -> Result<Held<'a>, String> {
    let copied = |kind| Held::Copied(Box::new(Node { kind, namespace: Namespace::Html, children: Vec::new() }));
    if let Some(node) = state.inert_documents.node(handle) {
        let bytes = match &node.kind {
            Kind::Parsed { source: ParsedSource::Loaded(index), .. } => return Ok(Held::Kept(&doc.nodes[*index])),
            Kind::Parsed { source: ParsedSource::Generated(index), .. } =>
                return Ok(Held::Shared(Rc::clone(&state.inert_documents.generated[*index].node))),
            Kind::Text(text) => text.used_bytes(),
            Kind::Element(tag) => tag.len(),
            Kind::ProcessingInstruction { target, data } => target.len().saturating_add(data.used_bytes()),
            Kind::Doctype(data) => data.used_bytes(),
            Kind::Document(_) | Kind::TemplateDocument { .. } | Kind::Fragment { .. } => return Err("A container has no markup of its own.".into()),
        };
        state.copies(bytes)?;
        return Ok(copied(match &state.inert_documents.node(handle).expect("the same node").kind {
            Kind::Text(text) => NodeKind::Text(text.try_clone()?),
            Kind::Element(tag) => NodeKind::Element {
                tag: script_clone_node::copy_text(tag)?, expanded_name: Vec::new(), id: None, href: None, attrs: Vec::new(),
            },
            Kind::ProcessingInstruction { target, data } =>
                NodeKind::ProcessingInstruction { target: script_clone_node::copy_text(target)?, data: data.try_clone()? },
            Kind::Doctype(data) => NodeKind::DocumentType(data.try_clone()?),
            _ => unreachable!("handled above"),
        }));
    }
    if let Some(node) = script_blank_frames::frame_node(state, handle) {
        let (bytes, kind) = (node_bytes(node), script_clone_node::copy_node_kind(&node.kind)?);
        state.copies(bytes)?;
        return Ok(copied(kind));
    }
    node_index(handle).and_then(|index| doc.nodes.get(index)).map(Held::Kept).ok_or_else(|| "A node of the markup is unavailable.".into())
}

/// Which part of a node becomes text, and what happens with text that no XML
/// parser would accept.
#[derive(Clone, Copy, PartialEq)]
pub(in crate::scripting) enum Part { Whole, WellFormed, WellFormedContent }

/// A prefix in scope. An entry gives way to a later one with the same prefix.
struct Binding { prefix: DomString, namespace: DomString, replaced_by: Option<usize> }

/// Prefixes and namespaces, where no namespace is the empty string.
type Names = Vec<(DomString, DomString)>;

/// The namespace that names without a prefix have.
type Inherited = Rc<DomString>;

/// Children that are being written.
struct Level { parent: u32, next: usize, inherited: Inherited, scope: usize, end: Option<(Option<DomString>, DomString)> }

struct Writer<'a> { state: &'a mut State, out: &'a mut Markup, bindings: Vec<Binding>, next_prefix: usize, strict: bool }

fn owned(text: &str) -> Result<DomString, String> { Ok(script_clone_node::copy_text(text)?.into()) }

fn push<T>(list: &mut Vec<T>, item: T) -> Result<(), String> {
    list.try_reserve(1).map_err(|_| "Cannot reserve XML serialization.")?;
    list.push(item);
    Ok(())
}

/// The characters of a string. An unpaired surrogate is none that XML allows.
fn characters(text: DomStringRef<'_>) -> impl Iterator<Item = char> + '_ {
    let mut units = std::char::decode_utf16(text.code_units());
    std::iter::from_fn(move || units.next().map(|ch| ch.unwrap_or('\u{FFFF}')))
}

fn legal(text: DomStringRef<'_>) -> bool { characters(text).all(xml::legal) }

fn local_name(text: DomStringRef<'_>) -> bool {
    let mut characters = characters(text);
    characters.next().is_some_and(|ch| ch != ':' && xml::name_start(ch)) && characters.all(|ch| ch != ':' && xml::name_part(ch))
}

fn declaration(attr: &Attribute) -> bool { attr.name.namespace_uri().is_some_and(|uri| *uri == XMLNS) }

/// Whether an attribute of the element declares this prefix.
fn declares(attrs: &[Attribute], prefix: &DomString) -> bool {
    attrs.iter().any(|attr| declaration(attr) && attr.name.prefix().is_some() && attr.name.local() == prefix)
}

fn attribute_entity(ch: u32) -> Option<&'static str> {
    Some(match ch { 38 => "&amp;", 34 => "&quot;", 60 => "&lt;", 9 => "&#9;", 10 => "&#xA;", 13 => "&#xD;", _ => return None })
}

fn text_entity(ch: u32) -> Option<&'static str> { Some(match ch { 38 => "&amp;", 60 => "&lt;", 62 => "&gt;", _ => return None }) }

impl Writer<'_> {
    fn refuse<T>(&mut self, message: &str) -> Result<T, String> {
        Err(self.state.exception("InvalidStateError", format!("This node cannot be written as well-formed XML: {message}")))
    }

    /// A character that XML does not allow ends strict serialization.
    fn check(&mut self, text: DomStringRef<'_>) -> Result<(), String> {
        if !self.strict { return Ok(()); }
        self.state.work(text.logical_bytes())?;
        if legal(text) { Ok(()) } else { self.refuse("a character is not allowed in XML.") }
    }

    fn put(&mut self, text: &str) -> Result<(), String> { self.out.push(self.state, text) }

    fn append(&mut self, text: DomStringRef<'_>) -> Result<(), String> { self.out.append(self.state, text) }

    fn copy(&mut self, text: &DomString) -> Result<DomString, String> {
        self.state.copies(text.used_bytes())?;
        text.try_clone()
    }

    fn name(&mut self, prefix: Option<&DomString>, local: DomStringRef<'_>) -> Result<(), String> {
        if let Some(prefix) = prefix { self.append(prefix.view())?; self.put(":")?; }
        self.append(local)
    }

    /// Writes ` name="value"`.
    fn attribute(&mut self, prefix: Option<&DomString>, local: DomStringRef<'_>, value: &DomString) -> Result<(), String> {
        self.check(value.view())?;
        self.put(" ")?;
        self.name(prefix, local)?;
        self.put("=\"")?;
        self.out.replaced(self.state, value.view(), attribute_entity)?;
        self.put("\"")
    }

    fn declare(&mut self, prefix: Option<&DomString>, namespace: &DomString) -> Result<(), String> {
        if self.strict && *namespace == XMLNS { return self.refuse("nothing can be bound to the namespace of declarations."); }
        match prefix {
            Some(prefix) => self.attribute(Some(&owned("xmlns")?), prefix.view(), namespace),
            None => self.attribute(None, DomStringRef::Scalar("xmlns"), namespace),
        }
    }

    /// The preferred prefix for a namespace if it is in scope, or the last one
    /// that is. `used` has the prefixes that the start tag already contains.
    fn find(&mut self, namespace: &DomString, preferred: Option<&DomString>, used: &Names) -> Result<Option<DomString>, String> {
        self.state.work(self.bindings.len())?;
        let matches = |binding: &&Binding| binding.replaced_by.is_none() && &binding.namespace == namespace;
        let count = self.bindings.iter().filter(matches).count();
        self.state.work(count.saturating_mul(used.len()))?;
        let mut found = None;
        for binding in self.bindings.iter().filter(matches) {
            if used.iter().any(|(prefix, other)| prefix == &binding.prefix && other != namespace) { continue; }
            found = Some(&binding.prefix);
            if preferred.is_some_and(|preferred| preferred == &binding.prefix) { break; }
        }
        let Some(found) = found.map(DomString::try_clone).transpose()? else { return Ok(None) };
        self.state.copies(found.used_bytes())?;
        Ok(Some(found))
    }

    fn bound(&mut self, prefix: &DomString, namespace: &DomString) -> Result<bool, String> {
        self.state.work(self.bindings.len())?;
        Ok(self.bindings.iter().any(|binding| binding.replaced_by.is_none() && &binding.prefix == prefix && &binding.namespace == namespace))
    }

    fn bind(&mut self, prefix: &DomString, namespace: &DomString) -> Result<(), String> {
        let index = self.bindings.len();
        self.state.work(index + 1)?;
        let (prefix, namespace) = (self.copy(prefix)?, self.copy(namespace)?);
        for binding in &mut self.bindings {
            if binding.replaced_by.is_none() && &binding.prefix == &prefix && &binding.namespace != &namespace { binding.replaced_by = Some(index); }
        }
        push(&mut self.bindings, Binding { prefix, namespace, replaced_by: None })
    }

    fn leave(&mut self, scope: usize) -> Result<(), String> {
        if self.bindings.len() == scope { return Ok(()); }
        self.state.work(self.bindings.len())?;
        self.bindings.truncate(scope);
        for binding in &mut self.bindings { if binding.replaced_by.is_some_and(|index| index >= scope) { binding.replaced_by = None; } }
        Ok(())
    }

    /// The own prefix of a name where nothing on the start tag stands against
    /// it, or a new one. Either is bound and has to be declared.
    fn new_prefix(&mut self, own: Option<&DomString>, namespace: &DomString, attrs: &[Attribute], used: &Names) -> Result<DomString, String> {
        self.state.work(attrs.len() + used.len())?;
        let free = own.filter(|own| **own != "xml" && **own != "xmlns" && !declares(attrs, own) && !used.iter().any(|(prefix, _)| prefix == *own));
        let prefix = match free {
            Some(own) => self.copy(own)?,
            None => loop {
                self.state.work(self.bindings.len() + attrs.len() + used.len() + 1)?;
                let prefix: DomString = format!("ns{}", self.next_prefix).into();
                self.next_prefix += 1;
                if !self.bindings.iter().any(|binding| &binding.prefix == &prefix) && !declares(attrs, &prefix)
                    && !used.iter().any(|(other, _)| other == &prefix) { break prefix; }
            },
        };
        self.bind(&prefix, namespace)?;
        Ok(prefix)
    }

    /// Binds the prefixes that the attributes declare. Returns those that the
    /// element adds, and the namespace that it declares for names without one.
    fn record<'b>(&mut self, attrs: &'b [Attribute]) -> Result<(Names, Option<&'b DomString>), String> {
        let (mut added, mut default) = (Vec::new(), None);
        for attr in attrs {
            self.state.work(1)?;
            if !declaration(attr) { continue; }
            let (prefix, namespace) = (attr.name.local(), &attr.value);
            if attr.name.prefix().is_none() { default = Some(namespace); continue; }
            if *namespace == XML || *prefix == "xml" || *prefix == "xmlns" || self.bound(prefix, namespace)? { continue; }
            // No prefix stands for names without a namespace.
            if !namespace.view().is_empty() { self.bind(prefix, namespace)?; }
            let entry = (self.copy(prefix)?, self.copy(namespace)?);
            push(&mut added, entry)?;
        }
        Ok((added, default))
    }

    /// Writes the start tag. Returns the level for the content of the element,
    /// or None when the tag is complete.
    fn start(&mut self, handle: u32, node: &Node, inherited: &Inherited, empty: bool) -> Result<Option<Level>, String> {
        let NodeKind::Element { tag, attrs, expanded_name, .. } = &node.kind else { unreachable!("the caller checked the kind") };
        let local = element_names::local(node.namespace, tag, expanded_name)?;
        let prefix = element_names::prefix(node.namespace, expanded_name)?;
        let namespace = match element_names::namespace(node.namespace, expanded_name)? {
            NamespaceRef::Null => DomString::new(),
            NamespaceRef::Static(uri) => owned(uri)?,
            NamespaceRef::Owned(uri) => self.copy(uri)?,
        };
        if self.strict && !local_name(local) { return self.refuse("the name of an element has a colon or is no XML name."); }
        let scope = self.bindings.len();
        let (added, default) = self.record(attrs)?;
        let (mut used, mut ignores_default, mut declared) = (Names::new(), false, false);
        let mut content = Rc::clone(inherited);
        let shared = |namespace: &DomString| namespace.try_clone().map(Rc::new);
        self.state.copies(namespace.used_bytes())?;
        let chosen = if **inherited == namespace {
            ignores_default = default.is_some();
            if namespace == XML { Some(owned("xml")?) } else { None }
        } else {
            let candidate = if prefix.is_some_and(|prefix| *prefix == "xmlns") {
                if self.strict { return self.refuse("an element has the prefix xmlns."); }
                Some(owned("xmlns")?)
            } else if namespace.view().is_empty() || prefix.is_none() && default.is_some_and(|default| default == &namespace) {
                None
            } else {
                self.find(&namespace, prefix, &used)?
            };
            let chosen = match (candidate, prefix) {
                (Some(candidate), _) => Some(candidate),
                (None, Some(own)) if !namespace.view().is_empty() => {
                    let new = self.new_prefix(Some(own), &namespace, attrs, &used)?;
                    declared = true;
                    Some(new)
                }
                _ => None,
            };
            if chosen.is_none() {
                if !default.is_some_and(|default| default == &namespace) { ignores_default = true; declared = true; }
                content = shared(&namespace)?;
            } else if let Some(default) = default.filter(|default| **default != XML) {
                content = shared(default)?;
            }
            chosen
        };
        self.put("<")?;
        self.name(chosen.as_ref(), local)?;
        if declared { self.declare(chosen.as_ref(), &namespace)?; }
        if let Some(prefix) = &chosen {
            let entry = (self.copy(prefix)?, self.copy(&namespace)?);
            push(&mut used, entry)?;
        }
        self.attributes(attrs, &added, ignores_default, &mut used)?;
        let html = namespace == HTML_NAMESPACE;
        let name = if let DomStringRef::Scalar(name) = local { name } else { "" };
        if empty && html && (serializes_as_void(name) || name == "menuitem") { self.put(" />")?; self.leave(scope)?; return Ok(None); }
        if empty && !html { self.put("/>")?; self.leave(scope)?; return Ok(None); }
        self.put(">")?;
        self.state.copies(local.logical_bytes())?;
        Ok(Some(Level { parent: handle, next: 0, inherited: content, scope, end: Some((chosen, local.try_owned()?)) }))
    }

    fn attributes(&mut self, attrs: &[Attribute], added: &Names, ignores_default: bool, used: &mut Names) -> Result<(), String> {
        for (index, attr) in attrs.iter().enumerate() {
            self.state.work(1 + added.len())?;
            let (prefix, local, value) = (attr.name.prefix(), attr.name.local(), &attr.value);
            if self.strict {
                self.state.work(index)?;
                if attrs[..index].iter().any(|other| other.name.same_expanded_name(&attr.name)) { return self.refuse("an element has an attribute twice."); }
            }
            let chosen = if declaration(attr) {
                if *value == XML { continue; }
                match prefix {
                    None if ignores_default => continue,
                    None => {}
                    Some(_) => {
                        let own = added.iter().any(|(prefix, namespace)| prefix == local && namespace == value);
                        if !own && self.bound(local, value)? { continue; }
                        if self.strict && value.view().is_empty() { return self.refuse("a prefix is declared for no namespace."); }
                        if self.strict && (*local == "xml" || *local == "xmlns") { return self.refuse("a reserved prefix is declared."); }
                    }
                }
                if self.strict && *value == XMLNS { return self.refuse("nothing can be bound to the namespace of declarations."); }
                prefix.map(|_| owned("xmlns")).transpose()?
            } else if let Some(namespace) = attr.name.namespace_uri() {
                let chosen = match self.find(namespace, prefix, used)? {
                    Some(prefix) => prefix,
                    None => {
                        let new = self.new_prefix(prefix, namespace, attrs, used)?;
                        self.declare(Some(&new), namespace)?;
                        new
                    }
                };
                let entry = (self.copy(&chosen)?, self.copy(namespace)?);
                push(used, entry)?;
                Some(chosen)
            } else {
                if self.strict && *local == "xmlns" { return self.refuse("an attribute without a namespace has the name xmlns."); }
                None
            };
            if self.strict && !local_name(local.view()) { return self.refuse("the name of an attribute has a colon or is no XML name."); }
            self.attribute(chosen.as_ref(), local.view(), value)?;
        }
        Ok(())
    }

    fn doctype(&mut self, data: &DocumentTypeData) -> Result<(), String> {
        let (public, system) = (data.public_id.view(), data.system_id.view());
        let has = |text: DomStringRef<'_>, quote: char| characters(text).any(|ch| ch == quote);
        if self.strict {
            self.state.work(public.logical_bytes())?;
            if !characters(public).all(xml::public_character) { return self.refuse("the public identifier has a character that is not allowed."); }
            self.check(system)?;
            if has(system, '"') && has(system, '\'') { return self.refuse("the system identifier has both kinds of quotation marks."); }
        }
        self.put("<!DOCTYPE ")?;
        self.append(data.name.view())?;
        if !public.is_empty() { self.put(" PUBLIC")?; } else if !system.is_empty() { self.put(" SYSTEM")?; }
        for text in [public, system] {
            if text.is_empty() { continue; }
            self.state.work(text.logical_bytes())?;
            let quote = if has(text, '"') { "'" } else { "\"" };
            self.put(" ")?;
            self.put(quote)?;
            self.append(text)?;
            self.put(quote)?;
        }
        self.put(">")
    }

    /// Everything except elements.
    fn leaf(&mut self, kind: &NodeKind) -> Result<(), String> {
        match kind {
            NodeKind::Text(data) => {
                self.check(data.view())?;
                self.out.replaced(self.state, data.view(), text_entity)
            }
            NodeKind::Cdata(data) => self.out.wrapped(self.state, "<![CDATA[", data, "]]>"),
            NodeKind::Comment(data) => {
                self.check(data.view())?;
                if self.strict {
                    let mut hyphen = false;
                    let doubled = characters(data.view()).any(|ch| std::mem::replace(&mut hyphen, ch == '-') && ch == '-');
                    if doubled || hyphen { return self.refuse("a comment has two hyphens in a row or ends with one."); }
                }
                self.out.wrapped(self.state, "<!--", data, "-->")
            }
            NodeKind::ProcessingInstruction { target, data } => {
                self.check(data.view())?;
                if self.strict {
                    if target.contains(':') || target.eq_ignore_ascii_case("xml") { return self.refuse("a processing instruction has a reserved target."); }
                    let mut mark = false;
                    if characters(data.view()).any(|ch| std::mem::replace(&mut mark, ch == '?') && ch == '>') {
                        return self.refuse("the data of a processing instruction ends it.");
                    }
                }
                self.out.processing_instruction(self.state, target, data)
            }
            NodeKind::DocumentType(data) => self.doctype(data),
            NodeKind::Element { .. } | NodeKind::DocumentFragment => unreachable!("the caller checked the kind"),
        }
    }
}

impl Bridge<'_> {
    /// Whether the markup of an element of this document is XML.
    pub(in crate::scripting) fn xml_markup(&self, element: u32) -> bool {
        self.inert_document_kind_for_node(element).unwrap_or(self.doc.kind) == crate::html::DocumentKind::Xml
    }

    fn markup_child(&self, parent: u32, index: usize) -> Option<u32> {
        if let Some(children) = self.inert_children(parent) { return children.get(index).copied(); }
        if script_blank_frames::frame_node(self.state, parent).is_some() { return self.frame_node_child(parent, index); }
        let node = if parent == DOCUMENT { 0 } else { node_index(parent)? };
        self.doc.dom_children(node).get(index).copied().map(node_handle)
    }

    pub(in crate::scripting) fn serialize_xml(&mut self, root: u32, part: Part) -> Result<Value, String> {
        let mut out = Markup::new();
        self.serialize_xml_into(root, part, &mut out)?;
        out.finish(self.state)
    }

    pub(super) fn serialize_xml_into(&mut self, root: u32, part: Part, out: &mut Markup) -> Result<(), String> {
        let strict = part != Part::Whole;
        let mut bindings = Vec::new();
        push(&mut bindings, Binding { prefix: owned("xml")?, namespace: owned(XML)?, replaced_by: None })?;
        let (mut next_prefix, mut levels) = (1, Vec::new());
        let nothing: Inherited = Rc::new(DomString::new());
        let container = |parent| Level { parent, next: 0, inherited: Rc::clone(&nothing), scope: 1, end: None };
        // The node to write next and the namespace around it.
        let mut now = None;
        match self.tree_walker_node_type(root).ok_or("The node of the markup is unavailable.")? {
            2 => return Ok(()),
            9 | 11 => push(&mut levels, container(root))?,
            1 if part == Part::WellFormedContent => {
                let content = if self.template_receiver(root) { self.template_fragment(root)? } else { root };
                push(&mut levels, container(content))?;
            }
            _ => now = Some((root, Rc::clone(&nothing))),
        }
        if strict && self.tree_walker_node_type(root) == Some(9) {
            let mut children = (0..).map_while(|index| self.markup_child(root, index));
            if !children.any(|child| self.tree_walker_node_type(child) == Some(1)) {
                return Err(self.state.exception("InvalidStateError", "A document without an element cannot be written as well-formed XML.".into()));
            }
        }
        loop {
            self.state.work(1)?;
            if now.is_none() {
                let Some(level) = levels.last_mut() else { return Ok(()) };
                let (parent, index) = (level.parent, level.next);
                level.next += 1;
                now = self.markup_child(parent, index).map(|child| (child, Rc::clone(&level.inherited)));
            }
            let Some((handle, inherited)) = now.take() else {
                let Some(Level { scope, end, .. }) = levels.pop() else { return Ok(()) };
                let mut writer = Writer { state: self.state, out: &mut *out, bindings, next_prefix, strict };
                writer.leave(scope)?;
                if let Some((prefix, local)) = end {
                    writer.put("</")?;
                    writer.name(prefix.as_ref(), local.view())?;
                    writer.put(">")?;
                }
                bindings = writer.bindings;
                continue;
            };
            let element = self.tree_walker_node_type(handle) == Some(1);
            let content = if element && self.template_receiver(handle) { self.template_fragment(handle)? } else { handle };
            let empty = element && self.markup_child(content, 0).is_none();
            let node = held(self.doc, self.state, handle)?;
            let mut writer = Writer { state: self.state, out: &mut *out, bindings, next_prefix, strict };
            if element {
                if let Some(level) = writer.start(content, &node, &inherited, empty)? { push(&mut levels, level)?; }
            } else {
                writer.leaf(&node.kind)?;
            }
            (bindings, next_prefix) = (writer.bindings, writer.next_prefix);
        }
    }

    pub(super) fn template_fragment(&mut self, element: u32) -> Result<u32, String> {
        match self.template_content(element)? { Value::Host(fragment) => Ok(fragment), _ => Err("The content of a template is unavailable.".into()) }
    }
}

#[cfg(test)]
#[path = "script_xml_markup_tests.rs"]
mod tests;
