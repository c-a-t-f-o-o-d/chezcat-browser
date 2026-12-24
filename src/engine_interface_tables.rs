//! The described interfaces over engine objects: installation, conversion of
//! arguments and calls. Register a new interface in INTERFACES.
use super::{Builtin, Declaration, Fault, Host, Runtime, Value};
use crate::interface_description::{Conversion, Exposure, Interface, Kind, Member, MemberNumber, Place, Registry, Step, Style, Type};
use std::sync::LazyLock;

static INTERFACES: &[&Interface<Objects>] = &[&super::headers_api::HEADERS];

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
    /// Converts its own arguments, and gets the target of `new`.
    Constructor(fn(&mut Runtime, &[Value], Option<usize>, &mut dyn Host) -> Result<Value, Fault>),
}

/// An installed function of a described interface.
#[derive(Clone, Copy)]
pub(super) enum Described { Constructor(usize), Operation(MemberNumber) }

struct Tables {
    interfaces: Vec<&'static Interface<Objects>>,
    registry: Registry<Objects>,
    /// By member number, then by argument count.
    conversions: Vec<Vec<Vec<Conversion>>>,
}

static TABLES: LazyLock<Tables> = LazyLock::new(|| Tables::new(INTERFACES).unwrap_or_else(|problems| panic!("{}", problems.join("\n"))));

/// What the engine cannot do for a member yet. A member that needs it must not
/// get a default answer instead.
fn missing(member: &Member<Objects>) -> Option<&'static str> {
    let known = |conversion: &Conversion| !conversion.nullable
        && matches!(conversion.step, Step::Pass | Step::String(Type::ByteString) | Step::Object(Type::CallbackFunction));
    if member.exposed.is_some() || member.secure_context { return Some("exposure"); }
    if member.place != Place::Prototype || !matches!(member.symbol, None | Some("iterator")) { return Some("this place"); }
    match member.kind {
        Kind::Operation { run: Run::Constructor(_), .. } => Some("a constructor as a member"),
        Kind::Operation { signatures: [signature], .. } if signature.variadic().is_none() =>
            (0..=signature.arguments.len()).any(|count| !member.conversions(count).iter().all(known)).then_some("this conversion"),
        Kind::Operation { .. } => Some("overloads and variadic arguments"),
        Kind::Attribute { .. } => Some("attributes"),
        Kind::Constant(_) => Some("constants"),
    }
}

impl Tables {
    fn new(interfaces: &[&'static Interface<Objects>]) -> Result<Self, Vec<String>> {
        let registry = Registry::new(interfaces)?;
        let mut problems = Vec::new();
        for interface in interfaces {
            let mut lacks = |name: &str, what: &str| problems.push(format!("{}.{name}: the engine lacks {what}", interface.name));
            if !interface.exposed.includes(Exposure::WINDOW) || interface.secure_context { lacks("constructor", "exposure"); }
            if !matches!(interface.constructor, Some((_, Run::Constructor(_)))) { lacks("constructor", "interfaces without one"); }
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
    pub(super) fn length(self) -> usize {
        match self {
            Self::Constructor(index) => TABLES.interfaces[index].length(),
            Self::Operation(number) => TABLES.registry.entry(number).member.required_arguments(),
        }
    }

    #[cfg(test)]
    pub(super) fn operation(interface: &str, name: &str) -> Self { Self::Operation(TABLES.registry.find(interface, name).unwrap()) }
}

impl Runtime {
    /// Installs the constructor and the members, in the order of the table.
    pub(super) fn install_described_interface(&mut self, name: &'static str, prototype: usize) -> Result<(), Fault> {
        let index = TABLES.interfaces.iter().position(|interface| interface.name == name)
            .ok_or_else(|| Fault::new(format!("{name} has no description.")))?;
        let constructor = self.native_function(Builtin::Described(Described::Constructor(index)), name)?;
        self.put_binding(self.global_environment, name.into(), Some(constructor), Declaration::Var, false)?;
        self.constructor_prototype(name, Value::Object(prototype))?;
        for member in TABLES.interfaces[index].members() {
            let number = TABLES.registry.find(name, member.name).expect("the registry has every member");
            let function = self.native_function(Builtin::Described(Described::Operation(number)), member.name)?;
            if member.symbol.is_some() {
                self.store_symbol_property(prototype, self.symbol_iterator.unwrap(), function.clone(), Some((true, true, true)))?;
            }
            self.store_property(prototype, member.name.into(), function, Some((true, true, true)))?;
        }
        self.store_symbol_property(prototype, self.symbol_to_string_tag.unwrap(), Value::String(name.into()), Some((false, false, true)))
    }

    pub(super) fn call_described(&mut self, described: Described, args: &[Value], this: Value, host: &mut dyn Host) -> Result<Value, Fault> {
        let number = match described {
            Described::Constructor(index) => return Err(Fault::exception("TypeError", format!("{} requires new.", TABLES.interfaces[index].name))),
            Described::Operation(number) => number,
        };
        let entry = TABLES.registry.entry(number);
        let (interface, member) = (entry.interface, entry.member);
        let id = match this {
            Value::Object(id) => { self.object(id)?; (interface.is)(self, id).then_some(id) }
            _ => None,
        }.ok_or_else(|| Fault::exception("TypeError", format!("{}.{} has an incompatible receiver.", interface.name, member.name)))?;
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
        let Some((_, Run::Constructor(run))) = TABLES.interfaces[index].constructor else { unreachable!("refused at registration") };
        run(self, args, new_target, host)
    }
}

#[cfg(test)]
#[path = "engine_interface_tables_tests.rs"]
mod tests;
