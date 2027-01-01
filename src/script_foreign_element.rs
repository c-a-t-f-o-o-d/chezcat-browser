//! The interfaces of SVG and MathML elements, and the members that HTML
//! elements have as well.
//! https://html.spec.whatwg.org/multipage/dom.html#htmlorsvgelement
use super::script_interface_tables::{Act, Behavior, ChildDocuments, Handles, Refusal};
use super::*;
use crate::interface_description::{Argument, DefaultValue, Exposure, Interface, LiveProperties, Member, Mixin, Parent, Signature, Type};
use crate::javascript::{ScriptedOperation, FOCUS_OPTIONS};

type Check = fn(&Bridge<'_>, u32, &[Value]) -> Result<(), Refusal>;
type Method = fn(&mut Bridge<'_>, u32, &[Value]) -> Result<Value, String>;

const fn method(check: Check, act: Method) -> Behavior { Behavior { child_documents: ChildDocuments::Refused, check, act: Act::Native(act) } }

const fn scripted(operation: ScriptedOperation) -> Behavior { Behavior { child_documents: ChildDocuments::Refused, check: readable, act: Act::Scripted(operation) } }

/// A property that tells whether an attribute is there.
const fn flag(name: &'static str, get: Method, set: Method) -> Member<Handles> {
    Member::attribute(name, Type::Boolean, method(readable, get), method(readable, set))
}

fn readable(bridge: &Bridge<'_>, object: u32, _: &[Value]) -> Result<(), Refusal> { bridge.native_node_access(object) }

/// Style and data objects refer to elements of the page itself.
fn page_element(bridge: &Bridge<'_>, object: u32, _: &[Value]) -> Result<(), Refusal> {
    bridge.native_node_access(object)?;
    if bridge.inert_node_type(object).is_none() { return Ok(()); }
    Err(("NotSupportedError", "Elements of a document without a window have no style or data objects yet.".into()))
}

/// `nonce` is not implemented. The other members are described or installed
/// for each kind of element.
static FOCUS: Mixin<Handles> = Mixin {
    name: "HTMLOrSVGOrMathMLElement",
    members: &[
        flag("autofocus", |bridge, object, _| bridge.foreign_attribute(object, "autofocus").map(|value| Value::Bool(value.is_some())),
            |bridge, object, args| bridge.set_foreign_attribute(object, "autofocus", args[0].truthy().then(String::new))),
        Member::operation("focus",
            &[Signature::new(&[Argument::or("options", Type::Dictionary(&FOCUS_OPTIONS), DefaultValue::EmptyDictionary).converts_itself()], Type::Undefined)],
            scripted(ScriptedOperation::FOCUS)),
        Member::operation("blur", &[Signature::new(&[], Type::Undefined)], scripted(ScriptedOperation::BLUR)),
    ],
};

static TAB_INDEX: Mixin<Handles> = Mixin {
    name: "HTMLOrSVGOrMathMLElement",
    members: &[
        Member::attribute("tabIndex", Type::LONG, method(readable, |bridge, object, _| bridge.foreign_tab_index(object)),
            method(readable, |bridge, object, args| bridge.set_foreign_attribute(object, "tabindex", Some(args[0].to_number().to_string())))),
    ],
};

/// The other members of HTMLElement have no description yet.
pub(super) static HTML: Interface<Handles> = Interface {
    name: "HTMLElement",
    parent: Parent::Described(&script_element_attribute_methods::ELEMENT),
    exposed: Exposure::WINDOW,
    secure_context: false,
    is: |bridge, object| bridge.html_reflection_receiver(object),
    constructor: None,
    mixins: &[&FOCUS],
    members: &[
        flag("inert", |bridge, object, _| bridge.foreign_attribute(object, "inert").map(|value| Value::Bool(value.is_some())),
            |bridge, object, args| bridge.set_foreign_attribute(object, "inert", args[0].truthy().then(String::new))),
        Member::attribute("innerText", Type::DomStringNullEmpty, method(readable, |bridge, object, _| bridge.rendered_text(object)), scripted(ScriptedOperation::SET_INNER_TEXT)),
        Member::attribute("outerText", Type::DomStringNullEmpty, method(readable, |bridge, object, _| bridge.rendered_text(object)), scripted(ScriptedOperation::SET_OUTER_TEXT)),
    ],
    live: LiveProperties::NONE,
};

/// The other members of SVGElement have no description yet.
pub(super) static SVG: Interface<Handles> = Interface {
    name: "SVGElement",
    parent: Parent::Described(&script_element_attribute_methods::ELEMENT),
    exposed: Exposure::WINDOW,
    secure_context: false,
    is: |bridge, object| bridge.foreign_node(object).is_some_and(|node| node.namespace == crate::html::Namespace::Svg),
    constructor: None,
    mixins: &[&FOCUS, &TAB_INDEX],
    members: &[],
    live: LiveProperties::NONE,
};

pub(super) static MATHML: Interface<Handles> = Interface {
    name: "MathMLElement",
    parent: Parent::Described(&script_element_attribute_methods::ELEMENT),
    exposed: Exposure::WINDOW,
    secure_context: false,
    is: |bridge, object| bridge.mathml_element(object),
    constructor: None,
    mixins: &[&FOCUS, &TAB_INDEX],
    members: &[
        // An assignment goes to the text of the declarations.
        Member::attribute("style", Type::DomString, method(page_element, |bridge, object, _| {
            Ok(Value::Host(STYLE_BASE + bridge.node(object)? as u32))
        }), method(page_element, |bridge, object, args| {
            let node = bridge.node(object)?;
            let source = bridge.text(&args[0])?;
            bridge.set_css_text(node, &source).map(|_| Value::Undefined)
        })),
        Member::read_only("dataset", Type::Interface("DOMStringMap"), method(page_element, |bridge, object, _| {
            Ok(Value::Host(DATASET_BASE + bridge.node(object)? as u32))
        })),
    ],
    live: LiveProperties::NONE,
};

impl Bridge<'_> {
    /// An element that is neither HTML nor in a child document.
    fn foreign_node(&self, object: u32) -> Option<&Node> {
        let node = match self.inert_import_source(object) {
            Some(script_inert_documents::ImportSource::Parsed { node, .. }) => node,
            Some(_) => return None,
            None => self.doc.nodes.get(node_index(object).filter(|&node| self.dom_accessible(node))?)?,
        };
        (matches!(node.kind, NodeKind::Element { .. }) && node.namespace != crate::html::Namespace::Html).then_some(node)
    }

    pub(super) fn mathml_element(&self, object: u32) -> bool { self.foreign_node(object).is_some_and(crate::html::is_mathml) }

    fn foreign_attribute(&mut self, object: u32, name: &str) -> Result<Option<String>, String> {
        let attributes = self.element_attribute_source(object).ok_or("The element has no attributes.")?;
        let value = attributes.iter().find(|attribute| attribute.name.html_is(name)).map(|attribute| attribute.value.to_string());
        let work = attributes.len() + value.as_ref().map_or(0, String::len);
        self.state.work(work)?;
        Ok(value)
    }

    fn set_foreign_attribute(&mut self, object: u32, name: &str, value: Option<String>) -> Result<Value, String> {
        if self.inert_node_type(object).is_some() {
            self.write_inert_attribute_ns(object, crate::html::AttributeName::unqualified(name.into()), value)?;
        } else {
            let node = self.node(object)?;
            self.attribute(node, name, value)?;
        }
        Ok(Value::Undefined)
    }

    fn foreign_tab_index(&mut self, object: u32) -> Result<Value, String> {
        let own = self.foreign_attribute(object, "tabindex")?.as_deref().and_then(forms::parse_tab_index);
        let link = self.foreign_node(object).is_some_and(|node| matches!(&node.kind, NodeKind::Element { tag, .. } if tag == "a"));
        Ok(Value::Number(f64::from(own.unwrap_or(if link { 0 } else { -1 }))))
    }
}

#[cfg(test)]
#[path = "script_foreign_element_tests.rs"]
mod tests;
