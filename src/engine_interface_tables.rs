//! The described interfaces over engine objects: installation, conversion of
//! arguments and calls. Register a new interface in INTERFACES.
use super::{Accessors, Builtin, Declaration, Fault, Host, Runtime, Value};
use crate::interface_description::{Assignment, Conversion, Exposure, Interface, Kind, Member, MemberNumber, Parent, Place, Registry, Step, Style, Type};
use std::sync::LazyLock;

static INTERFACES: &[&Interface<Objects>] = &[&super::headers_api::HEADERS, &super::point_api::READ_ONLY, &super::point_api::POINT,
    &super::matrix_api::READ_ONLY, &super::matrix_api::MUTABLE, &super::quad_api::INTERFACE, &super::rect_list_api::INTERFACE,
    &super::xml_serializer_api::INTERFACE, &super::font_face_api::INTERFACE, &super::font_face_api::EVENT_INTERFACE, &super::media_query_event_api::INTERFACE,
    &super::css_object_api::NAMESPACE];

/// Interfaces whose objects are engine objects with native data.
pub(super) struct Objects;

impl Style for Objects {
    type Run = Run;
    type Is = fn(&Runtime, usize) -> bool;
}

#[derive(Clone, Copy)]
pub(super) enum Run {
    /// Gets the converted arguments. Omitted ones are missing at the end.
    Member(fn(&mut Runtime, usize, Vec<Value>, &mut dyn Host) -> Result<Value, Fault>),
    /// A static member, which has no receiver and converts its own arguments.
    Static(fn(&mut Runtime, &[Value], &mut dyn Host) -> Result<Value, Fault>),
    /// Converts its own arguments, and gets the target of `new`.
    Constructor(fn(&mut Runtime, &[Value], Option<usize>, &mut dyn Host) -> Result<Value, Fault>),
}

/// An installed function of a described interface.
#[derive(Clone, Copy)]
pub(super) enum Described {
    Constructor(usize),
    /// A method or a getter.
    Operation(MemberNumber),
    Setter(MemberNumber),
}

struct Tables {
    interfaces: Vec<&'static Interface<Objects>>,
    registry: Registry<Objects>,
    /// By member number, then by argument count.
    conversions: Vec<Vec<Vec<Conversion>>>,
}

static TABLES: LazyLock<Tables> = LazyLock::new(|| Tables::new(INTERFACES).unwrap_or_else(|problems| panic!("{}", problems.join("\n"))));

const NUMBER: Step = Step::Number(Type::UNRESTRICTED_DOUBLE);

/// What the engine cannot do for a member yet. A member that needs it must not
/// get a default answer instead.
fn missing(member: &Member<Objects>) -> Option<&'static str> {
    let known = |conversion: &Conversion| !conversion.nullable
        && matches!(conversion.step, Step::Pass | Step::String(Type::ByteString) | Step::Object(Type::CallbackFunction) | NUMBER);
    if member.exposed.is_some() || member.secure_context { return Some("exposure"); }
    if !matches!(member.symbol, None | Some("iterator")) { return Some("this place"); }
    match (&member.kind, member.place) {
        (Kind::Operation { run: Run::Static(_), .. }, Place::Constructor) | (Kind::Operation { .. } | Kind::Attribute { .. }, Place::Prototype) => {}
        (Kind::Constant(_), _) => return Some("constants"),
        _ => return Some("this place"),
    }
    match member.kind {
        Kind::Operation { run: Run::Constructor(_), .. } => Some("a constructor as a member"),
        Kind::Operation { run: Run::Static(_), .. } if member.place == Place::Prototype => Some("a receiver"),
        Kind::Operation { run: Run::Static(_), signatures } =>
            (!signatures.iter().flat_map(|signature| signature.arguments).all(|argument| argument.own_conversion)).then_some("this conversion"),
        Kind::Operation { signatures: [signature], .. } if signature.variadic().is_none() =>
            (0..=signature.arguments.len()).any(|count| !member.conversions(count).iter().all(known)).then_some("this conversion"),
        Kind::Operation { .. } => Some("overloads and variadic arguments"),
        Kind::Attribute { get: Run::Member(_), set: Assignment::ReadOnly, .. } => None,
        Kind::Attribute { get: Run::Member(_), set: Assignment::Run(Run::Member(_)), .. } =>
            (!member.assignment().is_some_and(|value| known(&value))).then_some("this conversion"),
        Kind::Attribute { .. } => Some("this assignment"),
        Kind::Constant(_) => unreachable!("refused above"),
    }
}

impl Tables {
    fn new(interfaces: &[&'static Interface<Objects>]) -> Result<Self, Vec<String>> {
        let registry = Registry::new(interfaces)?;
        let mut problems = Vec::new();
        for interface in interfaces {
            let mut lacks = |name: &str, what: &str| problems.push(format!("{}.{name}: the engine lacks {what}", interface.name));
            if !interface.exposed.includes(Exposure::WINDOW) || interface.secure_context { lacks("constructor", "exposure"); }
            if !matches!(interface.constructor, None | Some((_, Run::Constructor(_)))) { lacks("constructor", "this constructor"); }
            for member in interface.members() { if let Some(what) = missing(member) { lacks(member.name, what); } }
        }
        if !problems.is_empty() { return Err(problems); }
        let conversions = registry.numbers().map(|number| {
            let member = registry.entry(number).member;
            let longest = member.signatures().iter().map(|signature| signature.arguments.len()).max().unwrap_or(0);
            (0..=longest).map(|count| member.conversions(count)).collect()
        }).collect();
        Ok(Self { interfaces: interfaces.to_vec(), registry, conversions })
    }
}

impl Described {
    pub(super) fn constructs(self, name: &str) -> bool { matches!(self, Self::Constructor(index) if TABLES.interfaces[index].name == name) }

    pub(super) fn length(self) -> usize {
        match self {
            Self::Constructor(index) => TABLES.interfaces[index].length(),
            Self::Operation(number) => TABLES.registry.entry(number).member.required_arguments(),
            Self::Setter(_) => 1,
        }
    }

    #[cfg(test)]
    pub(super) fn operation(interface: &str, name: &str) -> Self { Self::Operation(TABLES.registry.find(interface, name).unwrap()) }
}

impl Runtime {
    /// Installs the constructor and the members, in the order of the table.
    pub(super) fn install_described_interface(&mut self, name: &'static str, prototype: usize) -> Result<usize, Fault> {
        let index = TABLES.interfaces.iter().position(|interface| interface.name == name)
            .ok_or_else(|| Fault::new(format!("{name} has no description.")))?;
        let constructor = self.native_function(Builtin::Described(Described::Constructor(index)), name)?;
        let Value::Function(id) = constructor else { unreachable!() };
        self.put_binding(self.global_environment, name.into(), Some(constructor), Declaration::Var, false)?;
        self.constructor_prototype(name, Value::Object(prototype))?;
        for member in TABLES.interfaces[index].members() {
            let number = TABLES.registry.find(name, member.name).expect("the registry has every member");
            if let Kind::Attribute { set, .. } = member.kind {
                let mut accessor = |described, name: String| match self.native_function(Builtin::Described(described), &name)? {
                    Value::Function(id) => Ok(id),
                    _ => unreachable!(),
                };
                let get = Some(accessor(Described::Operation(number), format!("get {}", member.name))?);
                let set = if matches!(set, Assignment::ReadOnly) { None } else { Some(accessor(Described::Setter(number), format!("set {}", member.name))?) };
                self.store_accessor_property(prototype, member.name.into(), Accessors { get, set }, (true, true))?;
                continue;
            }
            let function = self.native_function(Builtin::Described(Described::Operation(number)), member.name)?;
            if member.place == Place::Constructor {
                self.store_property(self.function_properties[id], member.name.into(), function, Some((true, true, true)))?;
                continue;
            }
            if member.symbol.is_some() {
                self.store_symbol_property(prototype, self.symbol_iterator.unwrap(), function.clone(), Some((true, true, true)))?;
            }
            self.store_property(prototype, member.name.into(), function, Some((true, true, true)))?;
        }
        self.store_symbol_property(prototype, self.symbol_to_string_tag.unwrap(), Value::String(name.into()), Some((false, false, true)))?;
        Ok(id)
    }

    /// Installs a namespace: an ordinary object with functions.
    pub(super) fn install_described_namespace(&mut self, name: &'static str) -> Result<(), Fault> {
        let namespace = TABLES.interfaces.iter().find(|interface| interface.name == name && matches!(interface.parent, Parent::Namespace))
            .ok_or_else(|| Fault::new(format!("{name} is not described as a namespace.")))?;
        let object = self.new_object(None)?;
        for member in namespace.members() {
            let number = TABLES.registry.find(name, member.name).expect("the registry has every member");
            let function = self.native_function(Builtin::Described(Described::Operation(number)), member.name)?;
            self.store_property(object, member.name.into(), function, Some((true, true, true)))?;
        }
        self.store_symbol_property(object, self.symbol_to_string_tag.unwrap(), Value::String(name.into()), Some((false, false, true)))?;
        self.put_binding(self.global_environment, name.into(), Some(Value::Object(object)), Declaration::Var, false)
    }

    pub(super) fn call_described(&mut self, described: Described, args: &[Value], this: Value, host: &mut dyn Host) -> Result<Value, Fault> {
        let (number, sets) = match described {
            Described::Constructor(index) => return Err(Fault::exception("TypeError", format!("{} requires new.", TABLES.interfaces[index].name))),
            Described::Operation(number) => (number, false),
            Described::Setter(number) => (number, true),
        };
        let entry = TABLES.registry.entry(number);
        let (interface, member) = (entry.interface, entry.member);
        if let Kind::Operation { run: Run::Static(run), .. } = member.kind { return run(self, args, host); }
        let id = match this {
            Value::Object(id) => { self.object(id)?; (interface.is)(self, id).then_some(id) }
            _ => None,
        }.ok_or_else(|| Fault::exception("TypeError", format!("{}.{} has an incompatible receiver.", interface.name, member.name)))?;
        if let Kind::Attribute { get: Run::Member(get), set, .. } = member.kind {
            if !sets { return get(self, id, Vec::new(), host); }
            let (Assignment::Run(Run::Member(set)), Some(conversion)) = (set, member.assignment()) else { unreachable!("refused at registration") };
            let value = args.first().unwrap_or(&Value::Undefined);
            let value = if conversion.step == NUMBER { Value::Number(self.coordinate(value, host)?) } else { self.copy_value(value)? };
            return set(self, id, vec![value], host);
        }
        if args.len() < member.required_arguments() {
            return Err(Fault::exception("TypeError", format!("{}.{} lacks a required argument.", interface.name, member.name)));
        }
        let Kind::Operation { run: Run::Member(run), .. } = member.kind else { unreachable!("refused at registration") };
        let by_count = &TABLES.conversions[number.index()];
        let conversions = &by_count[args.len().min(by_count.len() - 1)];
        let mut converted = Vec::new();
        converted.try_reserve_exact(conversions.len()).map_err(|_| Fault::new("Could not reserve converted arguments."))?;
        // A conversion can run page code, so what is ready stays charged.
        let mut held = 0;
        for conversion in conversions {
            let value = self.headers_hold(held, |runtime| {
                let value = runtime.copy_value(&args[conversion.index])?;
                match conversion.step {
                    Step::String(_) => runtime.headers_byte_string(value, host).map(Value::String),
                    NUMBER => runtime.coordinate(&value, host).map(Value::Number),
                    Step::Object(_) if !matches!(value, Value::Function(_)) =>
                        Err(Fault::exception("TypeError", format!("{}.{} requires a function.", interface.name, member.name))),
                    _ => Ok(value),
                }
            })?;
            if let Value::String(text) = &value {
                if matches!(conversion.step, Step::String(_)) { held += text.capacity(); }
            }
            converted.push(value);
        }
        run(self, id, converted, host)
    }

    pub(super) fn construct_described(&mut self, index: usize, args: &[Value], new_target: Option<usize>, host: &mut dyn Host) -> Result<Value, Fault> {
        let interface = TABLES.interfaces[index];
        let Some((_, Run::Constructor(run))) = interface.constructor else {
            return Err(Fault::exception("TypeError", format!("{} cannot be constructed.", interface.name)));
        };
        run(self, args, new_target, host)
    }
}

#[cfg(test)]
#[path = "engine_interface_tables_tests.rs"]
mod tests;
