use super::*;
use crate::interface_description::{Argument, Assignment, LiveProperties, Parent, Signature};

#[test]
fn every_installed_function_has_the_length_of_its_description() {
    for (index, interface) in TABLES.interfaces.iter().enumerate() {
        assert_eq!(Described::Constructor(index).length(), interface.length());
        for member in interface.members() {
            let Described::Operation(number) = Described::operation(interface.name, member.name) else { unreachable!() };
            assert_eq!(Described::Operation(number).length(), member.required_arguments());
            assert!(TABLES.conversions[number.index()].iter().enumerate().all(|(count, conversions)| conversions.len() <= count), "{}", member.name);
        }
    }
    assert_eq!((Described::operation("Headers", "set").length(), Described::operation("Headers", "forEach").length()), (2, 1));
}

const MEMBER: Run = Run::Member(|_, _, _, _| Ok(Value::Undefined));
const STATIC: Run = Run::Static(|_, _, _| Ok(Value::Undefined));
const CONSTRUCTOR: Run = Run::Constructor(|_, _, _, _| Ok(Value::Undefined));

const fn sample(constructor: Option<(&'static [Signature], Run)>, members: &'static [Member<Objects>]) -> Interface<Objects> {
    Interface { name: "Sample", parent: Parent::None, exposed: Exposure::WINDOW, secure_context: false, is: |_, _| true, constructor,
        mixins: &[], members, live: LiveProperties::NONE }
}

#[test]
fn a_description_that_the_engine_cannot_serve_is_refused() {
    static MEMBERS: Interface<Objects> = sample(Some((&[], CONSTRUCTOR)), &[
        Member::constant("A", 1.0),
        Member::attribute_with("size", Type::DOUBLE, MEMBER, Assignment::ReadOnly),
        Member::attribute("width", Type::UNRESTRICTED_DOUBLE, MEMBER, MEMBER),
        Member::attribute("title", Type::DomString, MEMBER, MEMBER),
        Member::attribute_with("self", Type::Interface("Sample"), MEMBER, Assignment::Replace),
        Member::operation("text", &[Signature::new(&[Argument::new("a", Type::DomString)], Type::Undefined)], MEMBER),
        Member::operation("maybe", &[Signature::new(&[Argument::new("a", Type::Nullable(&Type::ByteString))], Type::Undefined)], MEMBER),
        Member::operation("own", &[Signature::new(&[Argument::new("a", Type::DomString).converts_itself()], Type::Undefined)], MEMBER),
        Member::operation("many", &[Signature::new(&[Argument::variadic("a", Type::ByteString)], Type::Undefined)], MEMBER),
        Member::operation("made", &[Signature::new(&[], Type::Undefined)], CONSTRUCTOR),
        Member::operation("fixed", &[Signature::new(&[], Type::Undefined)], MEMBER).at(Place::Constructor),
        Member::operation("loose", &[Signature::new(&[], Type::Undefined)], STATIC),
        Member::operation("general", &[Signature::new(&[Argument::new("a", Type::Any)], Type::Undefined)], STATIC).at(Place::Constructor),
        Member::operation("reads", &[Signature::new(&[Argument::new("a", Type::DomString)], Type::Undefined)], STATIC).at(Place::Constructor),
        Member::operation("tagged", &[Signature::new(&[], Type::Undefined)], MEMBER).symbol("asyncIterator"),
    ]);
    static ABSTRACT: Interface<Objects> = sample(None, &[]);
    static MISTAKEN: Interface<Objects> = sample(Some((&[], MEMBER)), &[]);
    let refused = |interface| Tables::new(&[interface]).err().unwrap();
    let lacks = |member: &str, what: &str| format!("Sample.{member}: the engine lacks {what}");
    assert_eq!(refused(&MEMBERS), [lacks("A", "constants"), lacks("title", "this conversion"), lacks("self", "this assignment"), lacks("text", "this conversion"), lacks("maybe", "this conversion"),
        lacks("many", "overloads and variadic arguments"), lacks("made", "a constructor as a member"), lacks("fixed", "this place"), lacks("loose", "a receiver"),
        lacks("general", "this conversion"), lacks("reads", "this conversion"), lacks("tagged", "this place")]);
    assert_eq!(refused(&MISTAKEN), [lacks("constructor", "this constructor")]);
    // The constructor of such an interface throws when it is called.
    assert!(Tables::new(&[&ABSTRACT]).is_ok());
}
