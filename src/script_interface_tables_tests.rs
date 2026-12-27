use super::*;
use crate::interface_description::{Argument, LiveProperties, Parent, Signature};

#[test]
fn every_operation_leads_to_its_own_member() {
    assert!(TABLES.members.len() >= 14);
    for (described, setter) in &TABLES.members {
        assert!(std::ptr::eq(operation(described.entry.operation).unwrap(), described), "{}", described.entry.member.name);
        assert_eq!(setter.is_some(), described.entry.setter.is_some());
        if let Some(setter) = setter {
            assert!(std::ptr::eq(operation(described.entry.setter.unwrap()).unwrap(), setter));
            assert_eq!((setter.assigns(), described.assigns()), (Some(described.entry.member.name), None));
        }
        assert!(!described.variadic() || described.conversions(3).is_empty(), "{}", described.entry.member.name);
        for count in 0..8 {
            assert!(described.conversions(count).iter().all(|&(index, _)| index < count), "{} with {count}", described.entry.member.name);
        }
    }
    assert!(operation("getattribute").is_none() && operation("").is_none());
}

#[test]
fn installation_takes_the_operations_and_the_length_from_the_table() {
    assert_eq!(installation("Element", "setAttributeNS"), Some(("setAttributeNS", None, 3)));
    assert_eq!(installation("Element", "toggleAttribute"), Some(("toggleAttribute", None, 1)));
    assert_eq!(installation("Element", "getAttributeNames"), Some(("\0Element.getAttributeNames", None, 0)));
    assert_eq!(installation("Element", "slot"), Some(("\0Element.get.slot", Some("\0Element.set.slot"), 0)));
    assert_eq!(installation("Document", "writeln"), Some(("\0Document.writeln", None, 0)));
    assert_eq!(installation("Element", "missing"), None);
    assert_eq!(installation("Node", "getAttribute"), None);
    assert!(describes("Element", "slot") && !describes("Node", "slot") && !describes("Element", "missing"));
}

const NOTHING: Behavior = Behavior { child_documents: ChildDocuments::Always, check: |_, _, _| Ok(()), act: Act::Native(|_, _, _| Ok(Value::Undefined)) };

const fn sample(members: &'static [Member<Handles>]) -> Interface<Handles> {
    Interface { name: "Sample", parent: Parent::None, exposed: Exposure::WINDOW, secure_context: false, is: |_, _| true, constructor: None,
        mixins: &[], members, live: LiveProperties::NONE }
}

#[test]
fn a_description_that_the_binding_calls_cannot_serve_is_refused() {
    const RESULT: Type = Type::Undefined;
    static OPERATIONS: Interface<Handles> = sample(&[
        Member::constant("A", 1.0),
        Member::operation("number", &[Signature::new(&[Argument::new("a", Type::LONG)], RESULT)], NOTHING),
        Member::operation("wide", &[Signature::new(&[Argument::new("a", Type::UNRESTRICTED_DOUBLE)], RESULT)], NOTHING),
        Member::operation("either", &[Signature::new(&[Argument::optional("a", Type::LONG)], RESULT)], NOTHING),
        Member::operation("optional", &[Signature::new(&[Argument::optional("a", Type::DomString)], RESULT)], NOTHING),
        Member::operation("overloads", &[Signature::new(&[], RESULT), Signature::new(&[Argument::new("a", Type::DomString)], RESULT)], NOTHING),
        Member::operation("many", &[Signature::new(&[Argument::variadic("a", Type::DomString)], RESULT)], NOTHING),
        Member::operation("more", &[Signature::new(&[Argument::new("a", Type::DomString), Argument::variadic("b", Type::DomString)], RESULT)], NOTHING),
        Member::operation("numbers", &[Signature::new(&[Argument::variadic("a", Type::DOUBLE)], RESULT)], NOTHING),
        Member::operation("own", &[Signature::new(&[Argument::new("a", Type::DOUBLE).converts_itself()], RESULT)], NOTHING),
        Member::operation("text", &[Signature::new(&[Argument::new("a", Type::Nullable(&Type::DomString))], RESULT)], NOTHING),
        Member::operation("secure", &[Signature::new(&[], RESULT)], NOTHING).secure_context(),
        Member::operation("fixed", &[Signature::new(&[], RESULT)], NOTHING).at(Place::Instance),
    ]);
    static ATTRIBUTES: Interface<Handles> = sample(&[
        Member::read_only("size", Type::DOUBLE, NOTHING),
        Member::attribute("width", Type::DOUBLE, NOTHING, NOTHING),
        Member::attribute("count", Type::LONG, NOTHING, NOTHING),
        Member::attribute("perhaps", Type::Nullable(&Type::LONG), NOTHING, NOTHING),
        Member::attribute("title", Type::DomString, NOTHING, NOTHING),
        Member::attribute("hint", Type::Nullable(&Type::DomString), NOTHING, NOTHING),
        Member::attribute("maybe", Type::Nullable(&Type::Boolean), NOTHING, NOTHING),
        Member::attribute_with("list", Type::Interface("DOMTokenList"), NOTHING, Assignment::Forward("value")),
        Member::attribute_with("self", Type::Interface("Sample"), NOTHING, Assignment::Replace),
    ]);
    let refused = |interface| Tables::new(&[interface]).err().unwrap();
    let lacks = |member: &str, what: &str| format!("Sample.{member}: the binding calls lack {what}");
    assert_eq!(refused(&OPERATIONS), [lacks("A", "constants"), lacks("wide", "this conversion"), lacks("either", "this conversion"), lacks("optional", "this conversion"),
        lacks("overloads", "overloads and variadic arguments"), lacks("more", "overloads and variadic arguments"), lacks("numbers", "overloads and variadic arguments"), lacks("secure", "exposure"), lacks("fixed", "this place")]);
    assert_eq!(refused(&ATTRIBUTES), [lacks("width", "this conversion"), lacks("perhaps", "this conversion"), lacks("maybe", "this conversion"), lacks("list", "this assignment"), lacks("self", "this assignment")]);
}
