//! The described interfaces over document handles, and the answers that the
//! binding functions take from them. Register a new interface in INTERFACES.
use super::*;
use crate::interface_description::{Assignment, Conversion, Entry, Exposure, Interface, Kind, Member, Place, Presence, Registry, Signature, Step, Style, Type};
use crate::javascript::{NativePromise, NativePromiseFailure, ScriptedOperation};
use std::sync::LazyLock;

static INTERFACES: &[&Interface<Handles>] = &[&script_document_write::INTERFACE, &script_element_attribute_methods::ELEMENT,
    &script_svg_time::ANIMATION, &script_svg_time::ROOT, &script_svg_time::TIME_EVENT, &script_svg_text::CONTENT,
    &script_svg_shape::GRAPHICS, &script_svg_shape::GEOMETRY, &script_svg_shape::PATH, &script_font_set::INTERFACE, &script_font_set::EVENT, &script_window_size::EVENT, &script_media_query_list::INTERFACE,
    &script_foreign_element::HTML, &script_image_decode::INTERFACE, &script_foreign_element::SVG, &script_foreign_element::MATHML];

/// Interfaces whose objects are handles to nodes and other native objects.
pub(super) struct Handles;

impl Style for Handles {
    type Run = Behavior;
    type Is = fn(&Bridge<'_>, u32) -> bool;
}

/// The kind and the message of an exception.
pub(super) type Refusal = (&'static str, String);

/// What a member does once its arguments are converted.
#[derive(Clone, Copy)]
pub(super) struct Behavior {
    pub(super) child_documents: ChildDocuments,
    /// Checks that end the call with an exception before it has an effect.
    pub(super) check: fn(&Bridge<'_>, u32, &[Value]) -> Result<(), Refusal>,
    pub(super) act: Act,
}

/// Whether nodes of an initial child document support a member.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum ChildDocuments { Refused, WhileConnected, Always }

#[derive(Clone, Copy)]
pub(super) enum Act {
    Native(fn(&mut Bridge<'_>, u32, &[Value]) -> Result<Value, String>),
    /// Creates script objects or runs other operations, so the engine runs it.
    Scripted(ScriptedOperation),
    /// Gets the promise that the call returns, and settles it later.
    Promised(fn(&mut Bridge<'_>, u32, NativePromise) -> Result<(), NativePromiseFailure>),
}

/// One installed operation: a method, a getter or a setter.
pub(super) struct Described {
    entry: &'static Entry<Handles>,
    behavior: Behavior,
    setter: bool,
    /// By argument count: the index, and true for a string preference.
    conversions: Vec<Vec<(usize, bool)>>,
}

struct Tables { registry: Registry<Handles>, members: Vec<(Described, Option<Described>)> }

static TABLES: LazyLock<Tables> = LazyLock::new(|| Tables::new(INTERFACES).unwrap_or_else(|problems| panic!("{}", problems.join("\n"))));

/// What the binding functions cannot do for a member yet. A member that needs
/// it must not get a default answer instead.
fn missing(interface: &Interface<Handles>, member: &Member<Handles>) -> Option<&'static str> {
    // The binding calls have string conversions. They leave a boolean to the
    // member, because that conversion neither fails nor runs page code.
    let text = |conversion: &Conversion| conversion.step == Step::String(Type::DomString) && !conversion.optional;
    let number = |conversion: &Conversion| matches!(conversion.step, Step::Number(Type::Float { unrestricted: false, .. })) && !conversion.optional && !conversion.nullable;
    let integer = |conversion: &Conversion| matches!(conversion.step, Step::Number(Type::Integer(_))) && !conversion.optional && !conversion.nullable;
    let known = |conversion: &Conversion| text(conversion) || number(conversion) || integer(conversion) || matches!(conversion.step, Step::Pass | Step::Boolean);
    if interface.exposed != Exposure::WINDOW || member.exposed.is_some() || interface.secure_context || member.secure_context { return Some("exposure"); }
    if member.place != Place::Prototype || !matches!((member.symbol, &member.kind), (None, _) | (Some("iterator"), Kind::Operation { .. })) { return Some("this place"); }
    match member.kind {
        Kind::Constant(_) => Some("constants"),
        Kind::Operation { signatures: [Signature { arguments: [only], .. }], .. } if only.presence == Presence::Variadic && only.ty == Type::DomString => None,
        Kind::Operation { signatures: [signature], .. } if signature.variadic().is_none() =>
            (0..=signature.arguments.len()).any(|count| !member.conversions(count).iter().all(known)).then_some("this conversion"),
        Kind::Operation { .. } => Some("overloads and variadic arguments"),
        Kind::Attribute { set: Assignment::Replace | Assignment::Forward(_), .. } => Some("this assignment"),
        // An assignment can take null as the empty string.
        Kind::Attribute { .. } => member.assignment().is_some_and(|value| value.step != Step::String(Type::DomStringNullEmpty) && !known(&value) || number(&value) || value.nullable && !text(&value)).then_some("this conversion"),
    }
}

impl Tables {
    fn new(interfaces: &[&'static Interface<Handles>]) -> Result<Self, Vec<String>> {
        let registry = Registry::new(interfaces)?;
        let problems: Vec<_> = interfaces.iter().flat_map(|interface| interface.members().filter_map(|member| {
            missing(interface, member).map(|what| format!("{}.{}: the binding calls lack {what}", interface.name, member.name))
        })).collect();
        if !problems.is_empty() { return Err(problems); }
        let entries: Vec<&'static Entry<Handles>> = registry.numbers().map(|number| {
            let entry = registry.entry(number);
            &*Box::leak(Box::new(Entry { ..*entry }))
        }).collect();
        let members = entries.into_iter().map(|entry| match entry.member.kind {
            Kind::Operation { run, .. } => (Described::new(entry, run, false), None),
            Kind::Attribute { get, set, .. } => (Described::new(entry, get, false),
                if let Assignment::Run(set) = set { Some(Described::new(entry, set, true)) } else { None }),
            Kind::Constant(_) => unreachable!("refused above"),
        }).collect();
        Ok(Self { registry, members })
    }

    fn operation(&self, name: &str) -> Option<&Described> {
        let (number, setter) = self.registry.operation(name)?;
        let (operation, assignment) = &self.members[number.index()];
        if setter { assignment.as_ref() } else { Some(operation) }
    }

    fn named<'a>(&'a self, name: &str) -> impl Iterator<Item = &'a (Described, Option<Described>)> {
        self.registry.members(name).iter().map(|number| &self.members[number.index()])
    }
}

/// The member that an installed operation runs.
pub(super) fn operation(name: &str) -> Option<&'static Described> { TABLES.operation(name) }

/// How a member is installed: its operation, its setter and its length.
pub(crate) fn installation(interface: &str, name: &str) -> Option<(&'static str, Option<&'static str>, usize)> {
    let entry = TABLES.registry.entry(TABLES.registry.find(interface, name)?);
    Some((entry.operation, entry.setter, entry.member.required_arguments()))
}

/// The described members of an interface in the order of their installation,
/// whether each is an attribute, and whether it is also the iterator.
pub(crate) fn members_of(interface: &'static str) -> impl Iterator<Item = (&'static str, bool, bool)> {
    TABLES.members.iter().map(|(member, _)| member.entry).filter(move |entry| entry.interface.name == interface)
        .map(|entry| (entry.member.name, matches!(entry.member.kind, Kind::Attribute { .. }), entry.member.symbol.is_some()))
}

/// Whether an interface has a described member with this name.
pub(super) fn describes(interface: &str, name: &str) -> bool {
    TABLES.named(name).any(|(member, _)| member.entry.interface.name == interface)
}

impl Described {
    fn new(entry: &'static Entry<Handles>, behavior: Behavior, setter: bool) -> Self {
        let longest = match entry.member.kind { Kind::Operation { signatures: [signature], .. } if signature.variadic().is_none() => signature.arguments.len(), _ => 0 };
        let conversions = (0..=longest).map(|count| entry.member.conversions(count).iter()
            .filter(|conversion| matches!(conversion.step, Step::String(_) | Step::Number(_)))
            .map(|conversion| (conversion.index, matches!(conversion.step, Step::String(_)))).collect()).collect();
        Self { entry, behavior, setter, conversions }
    }

    pub(super) fn readonly(&self) -> bool { self.entry.member.readonly() }

    pub(super) fn required(&self) -> usize { self.entry.member.required_arguments() }

    /// How many arguments a call must have so that the member runs. A method
    /// with a promise reports there what it lacks.
    pub(super) fn needed(&self) -> usize { if self.promises() { 0 } else { self.required() } }

    /// The length of a method. An accessor has none of its own.
    pub(super) fn length(&self) -> Option<usize> { matches!(self.entry.member.kind, Kind::Operation { .. }).then(|| self.required()) }

    fn promises(&self) -> bool {
        matches!(self.entry.member.kind, Kind::Operation { signatures: [Signature { returns: Type::Promise(_), .. }], .. })
    }

    /// Whether every argument is converted to a string.
    pub(super) fn variadic(&self) -> bool {
        matches!(self.entry.member.kind, Kind::Operation { signatures: [signature], .. } if signature.variadic().is_some())
    }

    pub(super) fn conversions(&self, count: usize) -> &[(usize, bool)] { &self.conversions[count.min(self.conversions.len() - 1)] }

    /// The type of an argument, and whether null and undefined become null.
    fn argument(&self, index: usize) -> Option<(Type, bool)> {
        let Kind::Operation { signatures: [signature], .. } = self.entry.member.kind else { return None };
        signature.argument(index).map(|argument| argument.ty.inner())
    }

    pub(super) fn nullable(&self, index: usize) -> bool { self.argument(index).is_some_and(|(_, nullable)| nullable) }

    /// Whether an argument keeps unpaired surrogates.
    pub(super) fn keeps_units(&self, index: usize) -> bool { matches!(self.argument(index), Some((Type::DomString, _))) }

    /// The attribute that a setter assigns to.
    pub(super) fn assigns(&self) -> Option<&'static str> { self.setter.then_some(self.entry.member.name) }

    pub(super) fn accepts(&self, bridge: &Bridge<'_>, receiver: u32) -> bool {
        (self.entry.interface.is)(bridge, receiver) && match self.behavior.child_documents {
            ChildDocuments::Refused => !bridge.is_frame_handle(receiver),
            ChildDocuments::WhileConnected => !bridge.is_frame_handle(receiver) || bridge.frame_traversal_node_type(receiver).is_some(),
            ChildDocuments::Always => true,
        }
    }

    pub(super) fn check(&self, bridge: &Bridge<'_>, object: u32, args: &[Value]) -> Result<(), Refusal> {
        if args.len() < self.needed() {
            return Err(("TypeError", format!("{} requires at least {} argument(s).", self.entry.member.name, self.required())));
        }
        for (index, value) in args.iter().enumerate() {
            let Some((ty, _)) = self.argument(index) else { continue };
            if matches!(ty, Type::Integer(_)) && matches!(value, Value::Symbol(_) | Value::BigInt(_)) {
                return Err(("TypeError", format!("{} requires a number.", self.entry.member.name)));
            }
            let Type::Float { single, unrestricted: false } = ty else { continue };
            let number = value.to_number();
            if !number.is_finite() || single && !(number as f32).is_finite() {
                return Err(("TypeError", format!("{} requires a finite number.", self.entry.member.name)));
            }
        }
        (self.behavior.check)(bridge, object, args)
    }

    pub(super) fn scripted(&self) -> Option<ScriptedOperation> {
        match self.behavior.act { Act::Scripted(operation) => Some(operation), _ => None }
    }

    /// What runs with the promise that the engine has made for the call.
    pub(super) fn promised(&self) -> Option<fn(&mut Bridge<'_>, u32, NativePromise) -> Result<(), NativePromiseFailure>> {
        match self.behavior.act { Act::Promised(act) => Some(act), _ => None }
    }

    pub(super) fn run(&self, bridge: &mut Bridge<'_>, object: u32, args: &[Value]) -> Result<Value, String> {
        let name = self.entry.member.name;
        if args.len() < self.required() { return Err(format!("{name} requires {} argument(s).", self.required())); }
        // Each call counts, so a loop of calls meets the limits on work and time.
        bridge.state.work(1)?;
        match self.behavior.act {
            Act::Native(act) if (0..args.len()).any(|index| matches!(self.argument(index), Some((Type::Integer(_), _)))) => {
                let whole = |(index, value): (usize, &Value)| match self.argument(index) {
                    Some((ty @ Type::Integer(_), _)) => ty.integer(value.to_number()).map(Value::Number).ok_or_else(|| format!("{name} requires a number in range.")),
                    _ => Ok(value.clone()),
                };
                act(bridge, object, &args.iter().enumerate().map(whole).collect::<Result<Vec<_>, _>>()?)
            }
            Act::Native(act) => act(bridge, object, args),
            Act::Scripted(_) | Act::Promised(_) => Err(format!("{name} is not a native operation.")),
        }
    }
}

/// An assignment to a described attribute.
pub(super) struct Assigned { described: &'static Described, readonly: bool, value: Option<Conversion> }

impl Assigned {
    pub(super) fn text(&self) -> bool { self.value.is_some_and(|value| matches!(value.step, Step::String(Type::DomString | Type::DomStringNullEmpty))) }

    /// Whether null becomes the empty string.
    pub(super) fn null_empties(&self) -> bool { self.value.is_some_and(|value| value.step == Step::String(Type::DomStringNullEmpty)) }

    pub(super) fn scripted(&self) -> Option<ScriptedOperation> { self.described.scripted() }

    /// Whether null and undefined are assigned as null.
    pub(super) fn nullable(&self) -> bool { self.value.is_some_and(|value| value.nullable) }

    /// The integer type that an assigned value is converted to.
    fn integer(&self) -> Option<Type> {
        match self.value?.step { Step::Number(ty @ Type::Integer(_)) => Some(ty), _ => None }
    }

    pub(super) fn number(&self) -> bool { self.integer().is_some() }

    pub(super) fn check(&self, bridge: &Bridge<'_>, object: u32, value: &Value) -> Result<(), Refusal> {
        if self.readonly { return Err(("TypeError", format!("{} is read-only.", self.described.entry.member.name))); }
        self.described.check(bridge, object, std::slice::from_ref(value))
    }

    pub(super) fn run(&self, bridge: &mut Bridge<'_>, object: u32, value: Value) -> Result<(), String> {
        if self.readonly { return Err(format!("{} is read-only.", self.described.entry.member.name)); }
        let value = match self.integer() {
            Some(ty) => Value::Number(ty.integer(value.to_number()).ok_or_else(|| format!("{} requires a number in range.", self.described.entry.member.name))?),
            None => value,
        };
        self.described.run(bridge, object, &[value]).map(|_| ())
    }
}

impl Bridge<'_> {
    /// The member that a property name reaches on the prototypes of an object.
    /// A form control with the same name comes first.
    pub(super) fn described_property(&self, object: u32, name: &str) -> Option<&'static Described> {
        self.described_member(object, name).filter(|_| !self.form_named_control(object, name))
    }

    pub(super) fn described_member(&self, object: u32, name: &str) -> Option<&'static Described> {
        TABLES.named(name).map(|(member, _)| member).find(|member| member.accepts(self, object))
    }

    /// Setters do not see the named controls of a form.
    pub(super) fn described_assignment(&self, object: u32, name: &str) -> Option<Assigned> {
        TABLES.named(name).find_map(|(member, setter)| {
            if !matches!(member.entry.member.kind, Kind::Attribute { .. }) { return None; }
            let described = setter.as_ref().unwrap_or(member);
            described.accepts(self, object).then(|| Assigned { described, readonly: setter.is_none(), value: member.entry.member.assignment() })
        })
    }
}

#[cfg(test)]
#[path = "script_interface_tables_tests.rs"]
mod tests;
