use super::*;
use super::DefaultValue as D;
use super::Type as T;

struct Table;
impl Style for Table { type Run = u8; type Is = fn(u32) -> bool; }

fn any_object(_: u32) -> bool { true }

const PLAIN: Interface<Table> = Interface {
    name: "Plain", parent: Parent::None, exposed: Exposure::WINDOW, secure_context: false, is: any_object,
    constructor: None, mixins: &[], members: &[], live: LiveProperties::NONE,
};

static NODE: Interface<Table> = Interface {
    name: "Node", parent: Parent::Named("EventTarget"),
    members: &[
        Member::constant("ELEMENT_NODE", 1.0),
        Member::read_only("parentNode", T::Nullable(&T::Interface("Node")), 1),
        Member::attribute("textContent", T::Nullable(&T::DomString), 2, 3),
        Member::operation("insertBefore", &[Signature::new(
            &[Argument::new("node", T::Interface("Node")), Argument::new("child", T::Nullable(&T::Interface("Node")))], T::Interface("Node"))], 4),
    ],
    ..PLAIN
};

static CHILD: Mixin<Table> = Mixin { name: "ChildNode", members: &[
    Member::operation("remove", &[Signature::new(&[], T::Undefined)], 5).unscopable(),
    Member::operation("after", &[Signature::new(&[Argument::variadic("nodes", T::Union(&[T::Interface("Node"), T::DomString]))], T::Undefined)], 6).unscopable(),
] };

static ELEMENT: Interface<Table> = Interface {
    name: "Element", parent: Parent::Described(&NODE), mixins: &[&CHILD],
    members: &[
        Member::operation("setAttributeNS", &[Signature::new(&[
            Argument::new("namespace", T::Nullable(&T::DomString)), Argument::new("qualifiedName", T::DomString), Argument::new("value", T::DomString),
        ], T::Undefined)], 7),
        Member::operation("toggleAttribute", &[Signature::new(
            &[Argument::new("qualifiedName", T::DomString), Argument::optional("force", T::Boolean)], T::Boolean)], 8),
        Member::attribute("innerHTML", T::DomStringNullEmpty, 9, 10),
        Member::attribute_with("classList", T::Interface("DOMTokenList"), 11, Assignment::Forward("value")),
    ],
    ..PLAIN
};

const NAMES: &[Argument] = &[Argument::new("name", T::ByteString), Argument::new("value", T::ByteString)];
static HEADERS: Interface<Table> = Interface {
    name: "Headers", exposed: Exposure::WINDOW.and(Exposure::WORKER),
    constructor: Some((&[Signature::new(&[Argument::optional("init", T::Union(&[T::Sequence(&T::Sequence(&T::ByteString)), T::Record(&T::ByteString, &T::ByteString)]))], T::Undefined)], 12)),
    members: &[
        Member::operation("append", &[Signature::new(NAMES, T::Undefined)], 13),
        Member::operation("entries", &[Signature::new(&[], T::Object)], 14).symbol("iterator"),
        Member::operation("forEach", &[Signature::new(
            &[Argument::new("callback", T::CallbackFunction), Argument::optional("thisArg", T::Any)], T::Undefined)], 15),
    ],
    ..PLAIN
};

fn member<'a>(registry: &'a Registry<Table>, interface: &str, name: &str) -> &'a Entry<Table> {
    registry.entry(registry.find(interface, name).unwrap_or_else(|| panic!("{interface}.{name}")))
}

fn steps(member: &Member<Table>, count: usize) -> Vec<Step> { member.conversions(count).into_iter().map(|conversion| conversion.step).collect() }

fn convert(ty: Type, number: f64) -> Option<f64> {
    let Type::Integer(integer) = ty else { panic!("not an integer") };
    integer.convert(number)
}

#[test]
fn described_facts_follow_from_the_signatures() {
    let registry = Registry::new(&[&NODE, &ELEMENT, &HEADERS]).unwrap_or_else(|problems| panic!("{problems:?}"));
    for (interface, name, required, readonly) in [
        ("Element", "setAttributeNS", 3, false), ("Element", "toggleAttribute", 1, false), ("Element", "remove", 0, false),
        ("Element", "after", 0, false), ("Element", "insertBefore", 2, false), ("Element", "innerHTML", 0, false),
        ("Element", "classList", 0, false), ("Node", "parentNode", 0, true), ("Node", "ELEMENT_NODE", 0, true),
        ("Headers", "append", 2, false), ("Headers", "entries", 0, false), ("Headers", "forEach", 1, false),
    ] {
        let found = member(&registry, interface, name).member;
        assert_eq!((found.required_arguments(), found.readonly()), (required, readonly), "{interface}.{name}");
    }
    assert_eq!((HEADERS.length(), NODE.length()), (0, 0));
}

#[test]
fn described_conversions_keep_the_order_of_the_arguments() {
    let registry = Registry::new(&[&NODE, &ELEMENT, &HEADERS]).ok().unwrap();
    let set = member(&registry, "Element", "setAttributeNS").member.conversions(5);
    assert_eq!(set.iter().map(|conversion| (conversion.index, conversion.step, conversion.nullable)).collect::<Vec<_>>(),
        [(0, Step::String(T::DomString), true), (1, Step::String(T::DomString), false), (2, Step::String(T::DomString), false)]);
    let toggle = member(&registry, "Element", "toggleAttribute").member;
    assert_eq!(steps(toggle, 0), []);
    assert_eq!(steps(toggle, 1), [Step::String(T::DomString)]);
    assert_eq!(toggle.conversions(2)[1], Conversion { index: 1, step: Step::Boolean, nullable: false, optional: true, default: D::None });
    let after = member(&registry, "Element", "after").member;
    assert_eq!(after.conversions(3).len(), 3, "each variadic value is converted");
    assert!(after.conversions(3).iter().all(|conversion| matches!(conversion.step, Step::Union(types) if types.len() == 2)));
    assert_eq!(steps(member(&registry, "Element", "insertBefore").member, 2), [Step::Object(T::Interface("Node")); 2]);
    assert_eq!(steps(member(&registry, "Headers", "forEach").member, 2), [Step::Object(T::CallbackFunction), Step::Pass]);
}

#[test]
fn described_assignments_convert_one_value_or_none() {
    let registry = Registry::new(&[&NODE, &ELEMENT]).ok().unwrap();
    let assignment = |interface, name| member(&registry, interface, name).member.assignment();
    assert_eq!(assignment("Element", "innerHTML").unwrap().step, Step::String(T::DomStringNullEmpty));
    let text = assignment("Node", "textContent").unwrap();
    assert_eq!((text.step, text.nullable, text.optional), (Step::String(T::DomString), true, false));
    for (interface, name) in [("Element", "classList"), ("Node", "parentNode"), ("Node", "insertBefore")] { assert_eq!(assignment(interface, name), None, "{name}"); }
    let own: Member<Table> = Member::attribute("value", T::Nullable(&T::DomString), 1, 2).converts_itself();
    assert_eq!(own.assignment().map(|value| (value.step, value.nullable)), Some((Step::Pass, false)));
}

#[test]
fn every_argument_type_has_its_step() {
    static INIT: Dictionary = Dictionary { name: "Init", parent: None, fields: &[Field::or("bubbles", T::Boolean, D::Boolean(false))] };
    for (ty, step) in [
        (T::Any, Step::Pass), (T::Undefined, Step::Pass), (T::Boolean, Step::Boolean), (T::BigInt, Step::BigInt),
        (T::LONG, Step::Number(T::LONG)), (T::UNSIGNED_LONG_LONG, Step::Number(T::UNSIGNED_LONG_LONG)),
        (T::DOUBLE, Step::Number(T::DOUBLE)), (T::UNRESTRICTED_DOUBLE, Step::Number(T::UNRESTRICTED_DOUBLE)),
        (T::DomString, Step::String(T::DomString)), (T::DomStringNullEmpty, Step::String(T::DomStringNullEmpty)),
        (T::ByteString, Step::String(T::ByteString)), (T::UsvString, Step::String(T::UsvString)),
        (T::Enumeration(&["a"]), Step::String(T::Enumeration(&["a"]))),
        (T::Object, Step::Object(T::Object)), (T::Symbol, Step::Object(T::Symbol)), (T::Interface("Node"), Step::Object(T::Interface("Node"))),
        (T::BufferSource, Step::Object(T::BufferSource)), (T::Dictionary(&INIT), Step::Object(T::Dictionary(&INIT))),
        (T::CallbackFunction, Step::Object(T::CallbackFunction)), (T::CallbackInterface("EventListener"), Step::Object(T::CallbackInterface("EventListener"))),
        (T::Sequence(&T::Any), Step::Object(T::Sequence(&T::Any))), (T::FrozenArray(&T::Any), Step::Object(T::FrozenArray(&T::Any))),
        (T::Record(&T::DomString, &T::Any), Step::Object(T::Record(&T::DomString, &T::Any))), (T::Promise(&T::Any), Step::Object(T::Promise(&T::Any))),
        (T::Union(&[T::DomString, T::Boolean]), Step::Union(&[T::DomString, T::Boolean])),
    ] {
        assert_eq!(Conversion::new(0, &Argument::new("value", ty)).step, step);
        assert_eq!(Conversion::new(0, &Argument::optional("value", ty).converts_itself()),
            Conversion { index: 0, step: Step::Pass, nullable: false, optional: false, default: D::None }, "{ty:?} converted by its member");
    }
}

#[test]
fn overloads_share_conversions_up_to_the_argument_that_differs() {
    static DRAW: Member<Table> = Member::operation("drawImage", &[
        Signature::new(&[Argument::new("image", T::Interface("Image")), Argument::new("x", T::DOUBLE), Argument::new("y", T::DOUBLE)], T::Undefined),
        Signature::new(&[Argument::new("image", T::Interface("Image")), Argument::new("x", T::DOUBLE), Argument::new("y", T::DOUBLE),
            Argument::new("width", T::DOUBLE), Argument::new("height", T::DOUBLE)], T::Undefined),
    ], 1);
    static SCROLL: Member<Table> = Member::operation("scrollTo", &[
        Signature::new(&[Argument::or("options", T::Dictionary(&Dictionary { name: "Options", parent: None, fields: &[] }), D::EmptyDictionary)], T::Undefined),
        Signature::new(&[Argument::new("x", T::UNRESTRICTED_DOUBLE), Argument::new("y", T::UNRESTRICTED_DOUBLE)], T::Undefined),
    ], 2);
    static SEND: Member<Table> = Member::operation("send", &[
        Signature::new(&[Argument::new("name", T::DomString), Argument::new("data", T::DomString)], T::Undefined),
        Signature::new(&[Argument::new("name", T::DomString), Argument::new("data", T::BufferSource)], T::Undefined),
    ], 3);
    assert_eq!((DRAW.required_arguments(), SCROLL.required_arguments(), SEND.required_arguments()), (3, 0, 2));
    assert_eq!([3, 4, 5, 9].map(|count| DRAW.conversions(count).len()), [3, 0, 5, 5], "no overload takes four arguments");
    assert_eq!([0, 1, 2, 3].map(|count| (SCROLL.conversions(count).len(), SCROLL.undecided(count))), [(0, None), (1, None), (2, None), (2, None)]);
    assert_eq!((steps(&SEND, 2), SEND.undecided(2)), (vec![Step::String(T::DomString)], Some(1)));
    let mut found = Vec::new();
    for member in [&DRAW, &SCROLL, &SEND] { member.problems(&mut found); }
    assert_eq!(found, Vec::<String>::new());
}

#[test]
fn integers_wrap_clamp_or_refuse_numbers_out_of_range() {
    for (ty, number, wrapped) in [
        (T::UNSIGNED_LONG, -1.0, 4294967295.0), (T::UNSIGNED_LONG, 4294967296.0, 0.0), (T::LONG, 2147483648.0, -2147483648.0),
        (T::LONG, -2147483649.0, 2147483647.0), (T::OCTET, 256.9, 0.0), (T::BYTE, 200.0, -56.0), (T::BYTE, -128.0, -128.0),
        (T::SHORT, 40000.0, -25536.0), (T::UNSIGNED_SHORT, 65537.5, 1.0), (T::LONG_LONG, -1.0, -1.0),
        (T::LONG_LONG, 9223372036854775808.0, -9223372036854775808.0), (T::UNSIGNED_LONG_LONG, 2251799813685249.5, 2251799813685249.0),
        (T::LONG, f64::NAN, 0.0), (T::LONG, f64::INFINITY, 0.0), (T::LONG, -0.9, 0.0),
    ] {
        let converted = convert(ty, number).unwrap();
        assert_eq!((converted, converted.is_sign_negative()), (wrapped, wrapped < 0.0), "{ty:?} {number}");
    }
    for (number, clamped) in [(-5.0, 0.0), (300.0, 255.0), (1.5, 2.0), (2.5, 2.0), (f64::INFINITY, 255.0), (f64::NAN, 0.0)] {
        assert_eq!(convert(T::OCTET.with_range(Range::Clamp), number), Some(clamped), "{number}");
    }
    for (ty, number, kept) in [(T::OCTET, 255.9, Some(255.0)), (T::OCTET, -0.9, Some(0.0)), (T::OCTET, 256.0, None), (T::OCTET, -1.0, None),
        (T::LONG, f64::NAN, None), (T::LONG, f64::NEG_INFINITY, None), (T::LONG_LONG, 9007199254740991.0, Some(9007199254740991.0)), (T::LONG_LONG, 9007199254740992.0, None)]
    {
        assert_eq!(convert(ty.with_range(Range::Enforce), number), kept, "{ty:?} {number}");
    }
}

#[test]
fn members_are_numbered_and_found_through_inheritance_and_mixins() {
    let registry = Registry::new(&[&ELEMENT, &NODE, &HEADERS]).ok().unwrap();
    assert_eq!(registry.find("Element", "insertBefore"), registry.find("Node", "insertBefore"));
    assert_eq!(member(&registry, "Element", "insertBefore").interface.name, "Node");
    assert_eq!(member(&registry, "Element", "after").interface.name, "Element", "a mixin member belongs to the including interface");
    assert_eq!(registry.find("Node", "after"), None);
    assert_eq!(registry.find("Element", "constructor"), None);
    assert_eq!(registry.find("Unknown", "after"), None);
    let numbers: std::collections::HashSet<_> = [&ELEMENT, &NODE, &HEADERS].into_iter()
        .flat_map(|interface| interface.members().map(|member| registry.find(interface.name, member.name).unwrap())).collect();
    assert_eq!(numbers.len(), registry.entries.len());
    assert_eq!(ELEMENT.members().map(|member| member.name).collect::<Vec<_>>(),
        ["setAttributeNS", "toggleAttribute", "innerHTML", "classList", "remove", "after"], "installation order");
    for (interface, ancestor, expected) in [("Element", "Node", true), ("Element", "EventTarget", true), ("Node", "Element", false), ("Headers", "Node", false), ("Unknown", "Unknown", false)] {
        assert_eq!(registry.inherits(interface, ancestor), expected, "{interface} {ancestor}");
    }
}

#[test]
fn installed_operations_lead_back_to_their_member() {
    static OLD: Interface<Table> = Interface { name: "Old", members: &[Member::constant("A", 1.0).called("plain"), Member::constant("remove", 1.0)], ..PLAIN };
    static CLASH: Interface<Table> = Interface { name: "Clash", members: &[Member::constant("B", 1.0).called("plain")], ..PLAIN };
    let registry = Registry::new(&[&NODE, &ELEMENT, &OLD]).ok().unwrap();
    assert_eq!(registry.operation("plain"), Some((registry.find("Old", "A").unwrap(), false)));
    assert_eq!(registry.operation("\0Element.remove"), Some((registry.find("Element", "remove").unwrap(), false)));
    let html = registry.find("Element", "innerHTML").unwrap();
    assert_eq!((registry.operation("\0Element.get.innerHTML"), registry.operation("\0Element.set.innerHTML")), (Some((html, false)), Some((html, true))));
    assert_eq!(registry.entry(registry.find("Element", "remove").unwrap()).operation, "\0Element.remove");
    assert_eq!((registry.operation("remove"), registry.operation("")), (None, None));
    assert_eq!(registry.members("remove"), [registry.find("Element", "remove").unwrap(), registry.find("Old", "remove").unwrap()]);
    assert!(registry.members("missing").is_empty());
    assert_eq!(registry.numbers().map(|number| registry.entry(number).member.name).filter(|&name| name == "remove").count(), 2);
    assert_eq!(Registry::new(&[&OLD, &CLASH]).err().unwrap(), ["Clash.B: another member is called \"plain\""]);
}

#[test]
fn exposure_combines_the_interface_the_member_and_the_secure_context() {
    static CRYPTO: Interface<Table> = Interface {
        name: "Crypto", exposed: Exposure::EVERYWHERE,
        members: &[Member::read_only("subtle", T::Interface("SubtleCrypto"), 1).secure_context(), Member::constant("A", 1.0).exposed(Exposure::WORKER)], ..PLAIN
    };
    let [subtle, constant] = CRYPTO.members else { unreachable!() };
    for (member, global, secure, expected) in [
        (None, Exposure::WORKLET, false, true), (Some(subtle), Exposure::WINDOW, false, false), (Some(subtle), Exposure::WINDOW, true, true),
        (Some(constant), Exposure::WINDOW, true, false), (Some(constant), Exposure::SHARED_WORKER, false, true),
    ] {
        assert_eq!(CRYPTO.exposed(member, global, secure), expected, "{:?} {global:?} {secure}", member.map(|member| member.name));
    }
    assert!(!ELEMENT.exposed(None, Exposure::DEDICATED_WORKER, true) && HEADERS.exposed(None, Exposure::DEDICATED_WORKER, false));
}

#[test]
fn dictionaries_read_inherited_fields_first() {
    static EVENT: Dictionary = Dictionary { name: "EventInit", parent: None, fields: &[Field::or("bubbles", T::Boolean, D::Boolean(false)), Field::or("composed", T::Boolean, D::Boolean(false))] };
    static CUSTOM: Dictionary = Dictionary { name: "CustomEventInit", parent: Some(&EVENT), fields: &[Field::or("arrival", T::Any, D::Null)] };
    assert_eq!(CUSTOM.reads().iter().map(|field| field.name).collect::<Vec<_>>(), ["bubbles", "composed", "arrival"]);
}

#[test]
fn registration_refuses_faulty_descriptions() {
    static REQUIRED: Dictionary = Dictionary { name: "Unsorted", parent: None, fields: &[Field::required("b", T::LONG), Field::new("a", T::LONG)] };
    static OPTIONAL: Dictionary = Dictionary { name: "Optional", parent: None, fields: &[Field::or("a", T::LONG, D::Text("x"))] };
    static FAULTY: Interface<Table> = Interface {
        name: "Faulty", parent: Parent::Named("Node"),
        members: &[
            Member::operation("order", &[Signature::new(&[Argument::optional("a", T::LONG), Argument::new("b", T::LONG)], T::Undefined)], 1),
            Member::operation("rest", &[Signature::new(&[Argument::variadic("a", T::LONG), Argument::optional("b", T::LONG)], T::Undefined)], 1),
            Member::operation("same", &[Signature::new(&[Argument::new("a", T::LONG)], T::Undefined), Signature::new(&[Argument::new("a", T::DOUBLE)], T::Undefined)], 1),
            Member::operation("sorted", &[Signature::new(&[Argument::new("a", T::Dictionary(&REQUIRED))], T::Undefined)], 1),
            Member::operation("trailing", &[Signature::new(&[Argument::new("a", T::Dictionary(&OPTIONAL))], T::Undefined)], 1),
            Member::operation("value", &[Signature::new(&[Argument::or("a", T::Enumeration(&["x"]), D::Text("y"))], T::Undefined)], 1),
            Member::operation("empty", &[], 1),
            Member::read_only("nullable", T::Nullable(&T::Any), 1),
            Member::read_only("union", T::Union(&[T::DomString, T::ByteString]), 1),
            Member::read_only("list", T::Sequence(&T::Any), 1).symbol("iterator"),
            Member::constant("empty", 1.0),
        ],
        ..PLAIN
    };
    let problems = Registry::new(&[&FAULTY, &NODE, &NODE]).err().unwrap();
    assert_eq!(problems, [
        "Faulty.order: b: required after an optional argument",
        "Faulty.rest: a: only the last argument is variadic",
        "Faulty.same: two overloads take the same 1 arguments",
        "Faulty.sorted: Unsorted: fields are not sorted",
        "Faulty.trailing: a: a trailing dictionary without required fields is optional",
        "Faulty.trailing: Optional.a: wrong default",
        "Faulty.value: a: the default is not of the type",
        "Faulty.empty: no signature",
        "Faulty.nullable: a type that cannot be nullable",
        "Faulty.union: two types of a union take the same values",
        "Faulty.list: only an operation has a second name",
        "Faulty.list: an attribute cannot have this type",
        "Faulty.empty: described twice",
        "Node: described twice",
        "Node.ELEMENT_NODE: described twice", "Node.parentNode: described twice", "Node.textContent: described twice", "Node.insertBefore: described twice",
        "Faulty: Node is described now",
    ]);
    assert_eq!(Registry::new(&[&ELEMENT]).err().unwrap(), ["Element: Node is not registered"]);
}

#[test]
fn a_namespace_has_its_members_itself_and_nothing_to_construct() {
    static GOOD: Interface<Table> = Interface { name: "Space", parent: Parent::Namespace, members: &[Member::operation("run", &[Signature::new(&[], T::Undefined)], 1).at(Place::Constructor)], ..PLAIN };
    static FAULTY: Interface<Table> = Interface { name: "Faulty", parent: Parent::Namespace, constructor: Some((&[Signature::new(&[], T::Undefined)], 1)),
        members: &[Member::operation("run", &[Signature::new(&[], T::Undefined)], 1)], ..PLAIN };
    let registry = Registry::new(&[&GOOD]).unwrap_or_else(|problems| panic!("{}", problems.join("\n")));
    assert!(registry.find("Space", "run").is_some() && !registry.inherits("Space", "Object"));
    assert_eq!(Registry::new(&[&FAULTY]).err().unwrap(), ["Faulty.constructor: a namespace has none", "Faulty.run: a namespace has no prototype and no instance"]);
}
