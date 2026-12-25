//! XMLSerializer, which has no state of its own.
//! https://html.spec.whatwg.org/multipage/dynamic-markup-insertion.html#the-xmlserializer-interface
use super::engine_interface_tables::{Objects, Run};
use super::{Fault, Ordinary, Runtime, Value};
use crate::interface_description::{Argument, Exposure, Interface, LiveProperties, Member, Parent, Signature, Type};

const NAME: &str = "XMLSerializer";

pub(super) static INTERFACE: Interface<Objects> = Interface {
    name: NAME,
    parent: Parent::None,
    exposed: Exposure::WINDOW,
    secure_context: false,
    is: |runtime, id| runtime.objects[id].xml_serializer,
    constructor: Some((&[Signature::new(&[], Type::Undefined)], Run::Constructor(|runtime, _, new_target, host| {
        let prototype = runtime.deferred_instance_prototype(new_target, NAME, |realm| realm.xml_serializer_prototype.map(Ordinary::Object), host)?;
        let id = runtime.new_object(None)?;
        let object = &mut runtime.objects[id];
        (object.prototype, object.xml_serializer) = (prototype, true);
        Ok(Value::Object(id))
    }))),
    mixins: &[],
    members: &[
        Member::operation("serializeToString", &[Signature::new(&[Argument::new("root", Type::Interface("Node")).converts_itself()], Type::DomString)],
            Run::Member(|runtime, _, args, host| {
                let Value::Host(node) = args[0] else { return Err(not_a_node()) };
                runtime.validate_native_access(node, host)?;
                if !host.genuine_node_argument(node) { return Err(not_a_node()); }
                let text = host.xml_text(node);
                let text = runtime.native_result(text, host)?;
                runtime.checked_value(text)
            })),
    ],
    live: LiveProperties::NONE,
};

fn not_a_node() -> Fault { Fault::exception("TypeError", "XMLSerializer.serializeToString requires a Node.") }

impl Runtime {
    pub(super) fn initialize_xml_serializer_api(&mut self) -> Result<usize, Fault> {
        let prototype = self.new_object(None)?;
        self.install_described_interface(NAME, prototype)?;
        Ok(prototype)
    }
}

#[cfg(test)]
#[path = "xml_serializer_api_tests.rs"]
mod tests;
