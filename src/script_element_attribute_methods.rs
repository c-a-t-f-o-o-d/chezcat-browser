//! The attribute methods of Element, and the slot attribute.
//! https://dom.spec.whatwg.org/#interface-element
#![deny(dead_code)]
use super::script_interface_tables::{Act, Behavior, ChildDocuments, Handles, Refusal};
use super::*;
use crate::interface_description::{Argument, Exposure, Interface, LiveProperties, Member, Parent, Signature, Type};
use crate::javascript::ScriptedOperation;

const NAMESPACE: Argument = Argument::new("namespace", Type::Nullable(&Type::DomString));
const LOCAL_NAME: Argument = Argument::new("localName", Type::DomString);
const QUALIFIED_NAME: Argument = Argument::new("qualifiedName", Type::DomString);
const VALUE: Argument = Argument::new("value", Type::DomString);
const TEXT: Type = Type::Nullable(&Type::DomString);
const ATTRIBUTE: Type = Type::Nullable(&Type::Interface("Attr"));

const fn read(act: fn(&mut Bridge<'_>, u32, &[Value]) -> Result<Value, String>) -> Behavior {
    Behavior { child_documents: ChildDocuments::WhileConnected, check: readable, act: Act::Native(act) }
}

const fn write(check: fn(&Bridge<'_>, u32, &[Value]) -> Result<(), Refusal>, act: fn(&mut Bridge<'_>, u32, &[Value]) -> Result<Value, String>) -> Behavior {
    Behavior { child_documents: ChildDocuments::Refused, check, act: Act::Native(act) }
}

/// The attribute methods and the methods that measure. The other members of
/// Element have no description yet.
pub(super) static ELEMENT: Interface<Handles> = Interface {
    name: "Element",
    parent: Parent::Named("Node"),
    exposed: Exposure::WINDOW,
    secure_context: false,
    is: |bridge, object| bridge.slottable(object) == Some(script_slottable::Slottable::Element),
    constructor: None,
    mixins: &[],
    members: &[
        Member::attribute("slot", Type::DomString,
            Behavior { child_documents: ChildDocuments::Always, check: readable, act: Act::Native(|bridge, object, _| bridge.element_slot_get(object)) },
            Behavior { child_documents: ChildDocuments::Always, check: readable, act: Act::Native(|bridge, object, args| bridge.element_slot_set(object, &args[0])) }),
        Member::operation("hasAttributes", &[Signature::new(&[], Type::Boolean)],
            read(|bridge, object, _| bridge.native_has_attributes(object))).called("hasAttributes"),
        Member::operation("getAttributeNames", &[Signature::new(&[], Type::Sequence(&Type::DomString))],
            Behavior { child_documents: ChildDocuments::WhileConnected, check: readable, act: Act::Scripted(ScriptedOperation::ATTRIBUTE_NAMES) }),
        Member::operation("getAttribute", &[Signature::new(&[QUALIFIED_NAME], TEXT)], read(|bridge, object, args| bridge.get_attribute(object, args))).called("getAttribute"),
        Member::operation("getAttributeNS", &[Signature::new(&[NAMESPACE, LOCAL_NAME], TEXT)], read(|bridge, object, args| bridge.get_attribute_ns(object, args))).called("getAttributeNS"),
        Member::operation("setAttribute", &[Signature::new(&[QUALIFIED_NAME, VALUE], Type::Undefined)],
            write(valid_name, |bridge, object, args| bridge.set_attribute(object, args))).called("setAttribute"),
        Member::operation("setAttributeNS", &[Signature::new(&[NAMESPACE, QUALIFIED_NAME, VALUE], Type::Undefined)],
            write(valid_namespace, |bridge, object, args| bridge.set_attribute_ns(object, args))).called("setAttributeNS"),
        Member::operation("removeAttribute", &[Signature::new(&[QUALIFIED_NAME], Type::Undefined)],
            write(unchecked, |bridge, object, args| bridge.remove_attribute(object, args))).called("removeAttribute"),
        Member::operation("removeAttributeNS", &[Signature::new(&[NAMESPACE, LOCAL_NAME], Type::Undefined)],
            write(unchecked, |bridge, object, args| bridge.remove_attribute_ns(object, args))).called("removeAttributeNS"),
        Member::operation("toggleAttribute", &[Signature::new(&[QUALIFIED_NAME, Argument::optional("force", Type::Boolean)], Type::Boolean)],
            Behavior { child_documents: ChildDocuments::Refused, check: toggled_name, act: Act::Scripted(ScriptedOperation::TOGGLE_ATTRIBUTE) }).called("toggleAttribute"),
        Member::operation("hasAttribute", &[Signature::new(&[QUALIFIED_NAME], Type::Boolean)], read(|bridge, object, args| bridge.has_attribute(object, args))).called("hasAttribute"),
        Member::operation("hasAttributeNS", &[Signature::new(&[NAMESPACE, LOCAL_NAME], Type::Boolean)], read(|bridge, object, args| bridge.has_attribute_ns(object, args))).called("hasAttributeNS"),
        Member::operation("getAttributeNode", &[Signature::new(&[QUALIFIED_NAME], ATTRIBUTE)],
            write(unchecked, |bridge, object, args| bridge.get_attribute_node(object, args))).called("getAttributeNode"),
        Member::operation("getAttributeNodeNS", &[Signature::new(&[NAMESPACE, LOCAL_NAME], ATTRIBUTE)],
            write(unchecked, |bridge, object, args| bridge.get_attribute_node_ns(object, args))).called("getAttributeNodeNS"),
        script_client_rects::CLIENT_RECTS, script_client_rects::BOUNDING_RECT,
    ],
    live: LiveProperties::NONE,
};

fn readable(bridge: &Bridge<'_>, object: u32, _: &[Value]) -> Result<(), Refusal> { bridge.native_node_access(object) }

fn unchecked(_: &Bridge<'_>, _: u32, _: &[Value]) -> Result<(), Refusal> { Ok(()) }

fn valid_name(_: &Bridge<'_>, _: u32, args: &[Value]) -> Result<(), Refusal> {
    if script_attribute_names::valid_attribute_name_dom(script_attribute_names::converted_name(&args[0])?) { return Ok(()); }
    Err(("InvalidCharacterError", "Invalid attribute local name.".into()))
}

fn toggled_name(bridge: &Bridge<'_>, object: u32, args: &[Value]) -> Result<(), Refusal> {
    bridge.native_node_access(object)?;
    valid_name(bridge, object, args)
}

fn valid_namespace(_: &Bridge<'_>, _: u32, args: &[Value]) -> Result<(), Refusal> {
    script_attribute_names::validate_namespace_dom(&args[0], script_attribute_names::converted_name(&args[1])?).map(|_| ())
}

impl Bridge<'_> {
    fn get_attribute(&mut self, object: u32, args: &[Value]) -> Result<Value, String> {
        if self.frame_traversal_node_type(object) == Some(1) { return self.child_qualified_attribute_read(object, args, false); }
        if self.inert_node_type(object) == Some(1) { return self.inert_element_attribute(object, &args[0]); }
        let (node, slot, _) = self.qualified_attribute(object, &args[0])?;
        let Some(slot) = slot else { return Ok(Value::Null) };
        let NodeKind::Element { attrs, .. } = &self.doc.nodes[node].kind else { unreachable!() };
        let value = &attrs[slot].value;
        if value.logical_bytes() > self.state.limits.host.string_bytes { return Err("Attribute value exceeds the host string bound.".into()); }
        self.state.copies(value.logical_bytes())?;
        Self::dom_string_copy(value)
    }

    fn has_attribute(&mut self, object: u32, args: &[Value]) -> Result<Value, String> {
        if self.frame_traversal_node_type(object) == Some(1) { return self.child_qualified_attribute_read(object, args, true); }
        if self.inert_node_type(object) == Some(1) {
            return Ok(Value::Bool(!matches!(self.inert_element_attribute(object, &args[0])?, Value::Null)));
        }
        Ok(Value::Bool(self.qualified_attribute(object, &args[0])?.1.is_some()))
    }

    fn set_attribute(&mut self, object: u32, args: &[Value]) -> Result<Value, String> {
        if self.inert_node_type(object) == Some(1) { return self.set_inert_attribute(object, args); }
        let (node, slot, qualified) = self.qualified_attribute(object, &args[0])?;
        let name = match slot {
            Some(slot) => self.copy_attribute_name(node, slot)?,
            None => crate::html::AttributeName::unqualified_dom(qualified),
        };
        let value = self.dom_text(&args[1])?;
        self.public_dom_attribute(node, name, Some(value), script_attr::InputPreparation::Pending)?;
        Ok(Value::Undefined)
    }

    fn remove_attribute(&mut self, object: u32, args: &[Value]) -> Result<Value, String> {
        if self.inert_node_type(object) == Some(1) { return self.remove_inert_attribute(object, &args[0]); }
        let (node, slot, qualified) = self.qualified_attribute(object, &args[0])?;
        // Only a known namespace proves that the attribute is absent.
        if self.doc.nodes[node].namespace != crate::html::Namespace::UnknownForeign { return self.remove_attribute_at(node, slot); }
        let name = match slot {
            Some(slot) => self.copy_attribute_name(node, slot)?,
            None => crate::html::AttributeName::unqualified_dom(qualified),
        };
        self.public_dom_attribute(node, name, None, script_attr::InputPreparation::Pending)?;
        Ok(Value::Undefined)
    }

    /// The node, the place of the attribute in its list, and the lookup name.
    fn qualified_attribute(&mut self, object: u32, name: &Value) -> Result<(usize, Option<usize>, DomString), String> {
        let node = self.node(object)?;
        let text = self.dom_text(name)?;
        let qualified = self.method_qualified_attribute_name(node, text)?;
        let slot = self.raw_attribute_slot(node, &qualified)?;
        Ok((node, slot, qualified))
    }
}

#[cfg(test)]
#[path = "script_element_attribute_methods_tests.rs"]
mod tests;
