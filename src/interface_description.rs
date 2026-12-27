//! One description per script interface, and the facts derived from it.
//! https://webidl.spec.whatwg.org/
//!
//! A description is a constant table in the interface's own file. It names the
//! interface, what it inherits, where it is exposed, and its members with
//! their types and the functions that run them. A member cannot be written
//! without its function, and a faulty description is refused at registration.
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

/// Separates interfaces over document handles from interfaces whose data lives
/// in the script engine. The description is the same for both.
pub(crate) trait Style: 'static {
    /// Runs a member on a checked receiver with converted arguments.
    type Run: Copy + Sync + 'static;
    /// Tells whether an object implements the interface.
    type Is: Copy + Sync + 'static;
}

/// The globals that have an interface or a member.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Exposure(u8);

impl Exposure {
    pub(crate) const WINDOW: Self = Self(1);
    pub(crate) const DEDICATED_WORKER: Self = Self(2);
    pub(crate) const SHARED_WORKER: Self = Self(4);
    pub(crate) const SERVICE_WORKER: Self = Self(8);
    pub(crate) const WORKLET: Self = Self(16);
    pub(crate) const WORKER: Self = Self(2 | 4 | 8);
    pub(crate) const EVERYWHERE: Self = Self(31);

    pub(crate) const fn and(self, other: Self) -> Self { Self(self.0 | other.0) }
    pub(crate) const fn includes(self, global: Self) -> bool { self.0 & global.0 != 0 }
}

/// What an integer type does with a number outside its range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Range { Wrap, Enforce, Clamp }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Integer { bits: u8, signed: bool, range: Range }

impl Integer {
    const fn new(bits: u8, signed: bool) -> Self { Self { bits, signed, range: Range::Wrap } }

    /// The integer for a converted number, or None where a TypeError is due.
    /// https://webidl.spec.whatwg.org/#abstract-opdef-converttoint
    pub(crate) fn convert(self, number: f64) -> Option<f64> {
        let modulus = 2f64.powi(i32::from(self.bits));
        // 64-bit bounds are the integers a number holds without rounding.
        let (low, high) = match (self.bits, self.signed) {
            (64, signed) => (if signed { 1.0 - 2f64.powi(53) } else { 0.0 }, 2f64.powi(53) - 1.0),
            (_, true) => (-modulus / 2.0, modulus / 2.0 - 1.0),
            (_, false) => (0.0, modulus - 1.0),
        };
        match self.range {
            Range::Enforce => {
                let whole = number.trunc();
                return (number.is_finite() && whole >= low && whole <= high).then_some(whole + 0.0);
            }
            Range::Clamp if !number.is_nan() => return Some(number.clamp(low, high).round_ties_even() + 0.0),
            _ if !number.is_finite() => return Some(0.0),
            _ => {}
        }
        // The remainder is exact. Adding the modulus only where the result
        // needs it keeps small negative 64-bit values exact as well.
        let rest = number.trunc() % modulus;
        let half = modulus / 2.0;
        Some(match self.signed {
            true if rest >= half => rest - modulus,
            true if rest < -half => rest + modulus,
            false if rest < 0.0 => rest + modulus,
            _ => rest,
        } + 0.0)
    }
}

/// The types that arguments, attributes and results have.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Type {
    Undefined,
    Any,
    Object,
    Symbol,
    Boolean,
    BigInt,
    Integer(Integer),
    /// An unrestricted type also takes infinities and NaN.
    Float { single: bool, unrestricted: bool },
    DomString,
    /// A DOMString for which null is the empty string.
    DomStringNullEmpty,
    ByteString,
    UsvString,
    Enumeration(&'static [&'static str]),
    Interface(&'static str),
    /// An ArrayBuffer or a view of one.
    BufferSource,
    Dictionary(&'static Dictionary),
    CallbackFunction,
    CallbackInterface(&'static str),
    Sequence(&'static Type),
    FrozenArray(&'static Type),
    Record(&'static Type, &'static Type),
    Promise(&'static Type),
    Union(&'static [Type]),
    Nullable(&'static Type),
}

impl Type {
    pub(crate) const BYTE: Self = Self::Integer(Integer::new(8, true));
    pub(crate) const OCTET: Self = Self::Integer(Integer::new(8, false));
    pub(crate) const SHORT: Self = Self::Integer(Integer::new(16, true));
    pub(crate) const UNSIGNED_SHORT: Self = Self::Integer(Integer::new(16, false));
    pub(crate) const LONG: Self = Self::Integer(Integer::new(32, true));
    pub(crate) const UNSIGNED_LONG: Self = Self::Integer(Integer::new(32, false));
    pub(crate) const LONG_LONG: Self = Self::Integer(Integer::new(64, true));
    pub(crate) const UNSIGNED_LONG_LONG: Self = Self::Integer(Integer::new(64, false));
    pub(crate) const DOUBLE: Self = Self::Float { single: false, unrestricted: false };
    pub(crate) const UNRESTRICTED_DOUBLE: Self = Self::Float { single: false, unrestricted: true };

    /// The same integer type with [EnforceRange] or [Clamp].
    pub(crate) const fn with_range(self, range: Range) -> Self {
        match self {
            Self::Integer(integer) => Self::Integer(Integer { bits: integer.bits, signed: integer.signed, range }),
            _ => panic!("Only an integer type has a range rule."),
        }
    }

    /// The value of an integer type for a converted number.
    pub(crate) fn integer(self, number: f64) -> Option<f64> {
        match self { Self::Integer(integer) => integer.convert(number), _ => None }
    }

    /// The type below any nullable wrapper, and whether there was one.
    pub(crate) fn inner(self) -> (Self, bool) {
        match self { Self::Nullable(inner) => (*inner, true), other => (other, false) }
    }

    fn category(self) -> Category {
        match self.inner().0 {
            Self::Undefined => Category::Undefined,
            Self::Any | Self::Nullable(_) | Self::Promise(_) | Self::Union(_) => Category::Any,
            Self::Object => Category::Object,
            Self::Symbol => Category::Symbol,
            Self::Boolean => Category::Boolean,
            Self::BigInt => Category::BigInt,
            Self::Integer(_) | Self::Float { .. } => Category::Number,
            Self::DomString | Self::DomStringNullEmpty | Self::ByteString | Self::UsvString | Self::Enumeration(_) => Category::String,
            Self::Interface(_) | Self::BufferSource => Category::Interface,
            Self::CallbackFunction => Category::Callback,
            Self::Dictionary(_) | Self::Record(..) | Self::CallbackInterface(_) => Category::Dictionary,
            Self::Sequence(_) | Self::FrozenArray(_) => Category::Sequence,
        }
    }

    /// Whether a value alone tells which of two overloads is meant.
    /// https://webidl.spec.whatwg.org/#dfn-distinguishable
    fn distinguishable(self, other: Self) -> bool {
        for (one, two) in [(self, other), (other, self)] {
            if let (Self::Union(types), _) = one.inner() { return types.iter().all(|&ty| ty.distinguishable(two)); }
        }
        let ((one, one_null), (two, two_null)) = (self.inner(), other.inner());
        let (first, second) = (self.category(), other.category());
        if one_null && (two_null || second == Category::Dictionary) || two_null && first == Category::Dictionary { return false; }
        match (first, second) {
            (Category::Any, _) | (_, Category::Any) => false,
            (Category::Undefined, Category::Dictionary) | (Category::Dictionary, Category::Undefined) => false,
            (Category::Object, kind) | (kind, Category::Object) => !kind.object_like(),
            (Category::Callback, Category::Dictionary) | (Category::Dictionary, Category::Callback) => false,
            (Category::Interface, Category::Interface) => one != two,
            _ => first != second,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Category { Undefined, Any, Object, Symbol, Boolean, BigInt, Number, String, Interface, Callback, Dictionary, Sequence }

impl Category {
    fn object_like(self) -> bool {
        matches!(self, Self::Object | Self::Interface | Self::Callback | Self::Dictionary | Self::Sequence)
    }
}

/// The value of an omitted argument or dictionary field.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum DefaultValue { None, Null, Boolean(bool), Number(f64), Text(&'static str), EmptySequence, EmptyDictionary }

impl DefaultValue {
    fn suits(self, ty: Type) -> bool {
        let (inner, nullable) = ty.inner();
        if let (Type::Union(types), false) = (inner, self == Self::Null) { return self == Self::None || types.iter().any(|&ty| self.suits(ty)); }
        match self {
            Self::None => true,
            Self::Null => nullable || inner == Type::Any || matches!(inner, Type::Union(types) if types.iter().any(|ty| ty.inner().1)),
            Self::Boolean(_) => matches!(inner, Type::Boolean | Type::Any),
            Self::Number(_) => matches!(inner, Type::Integer(_) | Type::Float { .. } | Type::Any),
            Self::Text(text) => match inner {
                Type::Enumeration(values) => values.contains(&text),
                Type::Any => true,
                _ => inner.category() == Category::String,
            },
            Self::EmptySequence => matches!(inner, Type::Sequence(_)),
            Self::EmptyDictionary => matches!(inner, Type::Dictionary(_)),
        }
    }
}

#[derive(Debug, PartialEq)]
pub(crate) struct Dictionary {
    pub(crate) name: &'static str,
    pub(crate) parent: Option<&'static Dictionary>,
    /// Sorted by name, which is the order a page can observe.
    pub(crate) fields: &'static [Field],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Field { pub(crate) name: &'static str, pub(crate) ty: Type, pub(crate) required: bool, pub(crate) default: DefaultValue }

impl Field {
    pub(crate) const fn new(name: &'static str, ty: Type) -> Self { Self { name, ty, required: false, default: DefaultValue::None } }
    pub(crate) const fn required(name: &'static str, ty: Type) -> Self { Self { name, ty, required: true, default: DefaultValue::None } }
    pub(crate) const fn or(name: &'static str, ty: Type, default: DefaultValue) -> Self { Self { name, ty, required: false, default } }
}

impl Dictionary {
    /// Every field in the order of its read: inherited dictionaries first.
    pub(crate) fn reads(&'static self) -> Vec<&'static Field> {
        let mut fields = self.parent.map_or_else(Vec::new, Self::reads);
        fields.extend(self.fields);
        fields
    }

    fn needed(&'static self) -> bool { self.reads().iter().any(|field| field.required) }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Presence { Required, Optional, Variadic }

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Argument {
    pub(crate) name: &'static str,
    pub(crate) ty: Type,
    pub(crate) presence: Presence,
    pub(crate) default: DefaultValue,
    /// The member converts the value itself. An existing member keeps this
    /// until its conversion moves into the shared code.
    pub(crate) own_conversion: bool,
}

impl Argument {
    const fn with(name: &'static str, ty: Type, presence: Presence, default: DefaultValue) -> Self {
        Self { name, ty, presence, default, own_conversion: false }
    }
    pub(crate) const fn new(name: &'static str, ty: Type) -> Self { Self::with(name, ty, Presence::Required, DefaultValue::None) }
    pub(crate) const fn optional(name: &'static str, ty: Type) -> Self { Self::with(name, ty, Presence::Optional, DefaultValue::None) }
    pub(crate) const fn or(name: &'static str, ty: Type, default: DefaultValue) -> Self { Self::with(name, ty, Presence::Optional, default) }
    pub(crate) const fn variadic(name: &'static str, ty: Type) -> Self { Self::with(name, ty, Presence::Variadic, DefaultValue::None) }
    pub(crate) const fn converts_itself(mut self) -> Self { self.own_conversion = true; self }
}

/// One way to call an operation or a constructor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Signature { pub(crate) arguments: &'static [Argument], pub(crate) returns: Type }

impl Signature {
    pub(crate) const fn new(arguments: &'static [Argument], returns: Type) -> Self { Self { arguments, returns } }

    pub(crate) fn required(&self) -> usize {
        self.arguments.iter().take_while(|argument| argument.presence == Presence::Required).count()
    }

    pub(crate) fn variadic(&self) -> Option<&'static Argument> {
        self.arguments.last().filter(|argument| argument.presence == Presence::Variadic)
    }

    /// The argument at a call position. A variadic one covers all later ones.
    pub(crate) fn argument(&self, index: usize) -> Option<&'static Argument> {
        self.arguments.get(index).or_else(|| self.variadic())
    }

    fn accepts(&self, count: usize) -> bool {
        count >= self.required() && (count <= self.arguments.len() || self.variadic().is_some())
    }
}

/// What the engine does with one value before the member runs. The steps of a
/// call run in order, because a conversion can run page code or fail.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Step {
    /// Hand over the value as it is.
    Pass,
    Boolean,
    BigInt,
    /// To a primitive with a number preference, then to this type.
    Number(Type),
    /// To a primitive with a string preference, then to this type.
    String(Type),
    /// Check or read an object: interfaces, dictionaries, callbacks, lists.
    Object(Type),
    /// Pick a member type by the value.
    Union(&'static [Type]),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Conversion {
    pub(crate) index: usize,
    pub(crate) step: Step,
    /// Null and undefined become null.
    pub(crate) nullable: bool,
    /// Undefined counts as omitted and takes the default.
    pub(crate) optional: bool,
    pub(crate) default: DefaultValue,
}

impl Conversion {
    fn new(index: usize, argument: &Argument) -> Self {
        let (inner, nullable) = argument.ty.inner();
        let step = match inner.category() {
            _ if argument.own_conversion => Step::Pass,
            Category::Boolean => Step::Boolean,
            Category::BigInt => Step::BigInt,
            Category::Number => Step::Number(inner),
            Category::String => Step::String(inner),
            _ => match inner {
                Type::Any | Type::Undefined => Step::Pass,
                Type::Union(types) => Step::Union(types),
                _ => Step::Object(inner),
            },
        };
        Self { index, step, nullable: nullable && !argument.own_conversion,
            optional: argument.presence == Presence::Optional && !argument.own_conversion, default: argument.default }
    }
}

/// What an assignment to an attribute does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Assignment<R> {
    ReadOnly,
    Run(R),
    /// [Replaceable]: an ordinary property takes the attribute's place.
    Replace,
    /// [PutForwards]: the value goes to this attribute of the current value.
    Forward(&'static str),
}

pub(crate) enum Kind<S: Style> {
    Operation { signatures: &'static [Signature], run: S::Run },
    Attribute { ty: Type, get: S::Run, set: Assignment<S::Run>, own_conversion: bool },
    Constant(f64),
}

/// The object a member is installed on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    Prototype,
    /// Static members, and all members of a namespace.
    Constructor,
    /// [LegacyUnforgeable] members, and all members of a global.
    Instance,
}

pub(crate) struct Member<S: Style> {
    pub(crate) name: &'static str,
    pub(crate) kind: Kind<S>,
    pub(crate) place: Place,
    pub(crate) unscopable: bool,
    pub(crate) secure_context: bool,
    /// None is the exposure of the interface.
    pub(crate) exposed: Option<Exposure>,
    /// The well-known symbol under which the same function is installed too.
    pub(crate) symbol: Option<&'static str>,
    /// The operation name that other code already uses for an older method.
    pub(crate) called: Option<&'static str>,
}

impl<S: Style> Member<S> {
    const fn new(name: &'static str, kind: Kind<S>) -> Self {
        Self { name, kind, place: Place::Prototype, unscopable: false, secure_context: false, exposed: None, symbol: None, called: None }
    }
    pub(crate) const fn operation(name: &'static str, signatures: &'static [Signature], run: S::Run) -> Self {
        Self::new(name, Kind::Operation { signatures, run })
    }
    pub(crate) const fn read_only(name: &'static str, ty: Type, get: S::Run) -> Self {
        Self::attribute_with(name, ty, get, Assignment::ReadOnly)
    }
    pub(crate) const fn attribute(name: &'static str, ty: Type, get: S::Run, set: S::Run) -> Self {
        Self::attribute_with(name, ty, get, Assignment::Run(set))
    }
    pub(crate) const fn attribute_with(name: &'static str, ty: Type, get: S::Run, set: Assignment<S::Run>) -> Self {
        Self::new(name, Kind::Attribute { ty, get, set, own_conversion: false })
    }
    pub(crate) const fn constant(name: &'static str, value: f64) -> Self { Self::new(name, Kind::Constant(value)) }

    pub(crate) const fn at(mut self, place: Place) -> Self { self.place = place; self }
    pub(crate) const fn unscopable(mut self) -> Self { self.unscopable = true; self }
    pub(crate) const fn secure_context(mut self) -> Self { self.secure_context = true; self }
    pub(crate) const fn exposed(mut self, exposure: Exposure) -> Self { self.exposed = Some(exposure); self }
    pub(crate) const fn symbol(mut self, symbol: &'static str) -> Self { self.symbol = Some(symbol); self }
    pub(crate) const fn called(mut self, operation: &'static str) -> Self { self.called = Some(operation); self }
    /// The setter converts its value itself.
    pub(crate) const fn converts_itself(mut self) -> Self {
        match &mut self.kind {
            Kind::Attribute { own_conversion, .. } => *own_conversion = true,
            _ => panic!("Mark the arguments of an operation."),
        }
        self
    }

    pub(crate) fn signatures(&self) -> &'static [Signature] {
        match self.kind { Kind::Operation { signatures, .. } => signatures, _ => &[] }
    }

    /// Fewer arguments are a TypeError. This is also the function's length.
    pub(crate) fn required_arguments(&self) -> usize {
        self.signatures().iter().map(Signature::required).min().unwrap_or(0)
    }

    pub(crate) fn readonly(&self) -> bool {
        matches!(self.kind, Kind::Constant(_) | Kind::Attribute { set: Assignment::ReadOnly, .. })
    }

    /// The conversions of a call with this many arguments, in order.
    /// Overloads agree on them up to the argument that tells them apart. That
    /// one and the later ones depend on its value; `undecided` names it.
    pub(crate) fn conversions(&self, count: usize) -> Vec<Conversion> {
        let candidates = self.candidates(count);
        let Some(first) = candidates.first() else { return Vec::new() };
        let end = self.undecided(count).unwrap_or(count);
        (0..end).map_while(|index| Some(Conversion::new(index, first.argument(index)?))).collect()
    }

    pub(crate) fn undecided(&self, count: usize) -> Option<usize> {
        let candidates = self.candidates(count);
        let (first, others) = candidates.split_first()?;
        (0..count).find(|&index| others.iter().any(|other| match (first.argument(index), other.argument(index)) {
            (Some(one), Some(two)) => one.ty != two.ty || one.presence != two.presence || one.own_conversion != two.own_conversion,
            (one, two) => one.is_some() != two.is_some(),
        }))
    }

    /// The overloads that take this many arguments. Extra ones are ignored.
    fn candidates(&self, count: usize) -> Vec<&'static Signature> {
        let longest = self.signatures().iter().map(|signature| if signature.variadic().is_some() { usize::MAX } else { signature.arguments.len() }).max();
        let count = count.min(longest.unwrap_or(0));
        self.signatures().iter().filter(|signature| signature.accepts(count)).collect()
    }

    /// The conversion of an assigned value.
    pub(crate) fn assignment(&self) -> Option<Conversion> {
        let Kind::Attribute { ty, set: Assignment::Run(_), own_conversion, .. } = self.kind else { return None };
        let mut value = Argument::new(self.name, ty);
        value.own_conversion = own_conversion;
        Some(Conversion::new(0, &value))
    }

    fn problems(&self, found: &mut Vec<String>) {
        if self.symbol.is_some() && !matches!(self.kind, Kind::Operation { .. }) { found.push("only an operation has a second name".into()); }
        if let Kind::Attribute { ty, .. } = self.kind {
            if matches!(ty.inner().0, Type::Sequence(_) | Type::Record(..) | Type::Dictionary(_)) { found.push("an attribute cannot have this type".into()); }
            type_problems(ty, found);
        }
        if let Kind::Operation { signatures: [], .. } = self.kind { found.push("no signature".into()); }
        signature_problems(self.signatures(), found);
    }
}

fn signature_problems(signatures: &'static [Signature], found: &mut Vec<String>) {
    for signature in signatures {
        let mut optional = false;
        for (index, argument) in signature.arguments.iter().enumerate() {
            let name = argument.name;
            if optional && argument.presence == Presence::Required { found.push(format!("{name}: required after an optional argument")); }
            if argument.presence == Presence::Variadic && index + 1 != signature.arguments.len() { found.push(format!("{name}: only the last argument is variadic")); }
            optional |= argument.presence != Presence::Required;
            if let Type::Dictionary(dictionary) = argument.ty.inner().0 {
                let trailing = signature.arguments[index + 1..].iter().all(|later| later.presence != Presence::Required);
                if argument.presence == Presence::Required && trailing && !dictionary.needed() { found.push(format!("{name}: a trailing dictionary without required fields is optional")); }
            }
            if !argument.default.suits(argument.ty) { found.push(format!("{name}: the default is not of the type")); }
            type_problems(argument.ty, found);
        }
        type_problems(signature.returns, found);
    }
    for (index, one) in signatures.iter().enumerate() {
        for two in &signatures[index + 1..] {
            let longest = one.arguments.len().max(two.arguments.len());
            for count in (0..=longest).filter(|&count| one.accepts(count) && two.accepts(count)) {
                let distinct = (0..count).any(|index| matches!((one.argument(index), two.argument(index)), (Some(one), Some(two)) if one.ty.distinguishable(two.ty)));
                if !distinct { found.push(format!("two overloads take the same {count} arguments")); }
            }
        }
    }
}

fn type_problems(ty: Type, found: &mut Vec<String>) {
    match ty {
        Type::Nullable(inner) => {
            if matches!(inner, Type::Nullable(_) | Type::Any | Type::Undefined | Type::Dictionary(_) | Type::Promise(_)) { found.push("a type that cannot be nullable".into()); }
            type_problems(*inner, found);
        }
        Type::Sequence(inner) | Type::FrozenArray(inner) | Type::Promise(inner) => type_problems(*inner, found),
        Type::Record(key, value) => {
            if !matches!(key, Type::DomString | Type::ByteString | Type::UsvString) { found.push("a record key is a string".into()); }
            type_problems(*value, found);
        }
        Type::Union(types) => {
            for (index, &one) in types.iter().enumerate() {
                if types[index + 1..].iter().any(|&two| !one.distinguishable(two)) { found.push("two types of a union take the same values".into()); }
                type_problems(one, found);
            }
        }
        Type::Enumeration([]) => found.push("an enumeration without values".into()),
        Type::Dictionary(dictionary) => {
            if !dictionary.fields.windows(2).all(|pair| pair[0].name < pair[1].name) { found.push(format!("{}: fields are not sorted", dictionary.name)); }
            for field in dictionary.fields {
                if field.required && field.default != DefaultValue::None || !field.default.suits(field.ty) { found.push(format!("{}.{}: wrong default", dictionary.name, field.name)); }
                type_problems(field.ty, found);
            }
        }
        _ => {}
    }
}

/// Members that several interfaces include.
pub(crate) struct Mixin<S: Style> { pub(crate) name: &'static str, pub(crate) members: &'static [Member<S>] }

pub(crate) enum Parent<S: Style> {
    None,
    Described(&'static Interface<S>),
    /// An interface that has no description yet.
    Named(&'static str),
    /// No interface at all: a namespace object, which has its members itself.
    /// https://webidl.spec.whatwg.org/#es-namespaces
    Namespace,
}

/// The properties of a legacy platform object that follow its data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LiveProperties { pub(crate) indexed: bool, pub(crate) named: bool, pub(crate) hides_members: bool }

impl LiveProperties {
    pub(crate) const NONE: Self = Self { indexed: false, named: false, hides_members: false };
}

pub(crate) struct Interface<S: Style> {
    pub(crate) name: &'static str,
    pub(crate) parent: Parent<S>,
    pub(crate) exposed: Exposure,
    pub(crate) secure_context: bool,
    pub(crate) is: S::Is,
    /// None makes `new` throw.
    pub(crate) constructor: Option<(&'static [Signature], S::Run)>,
    pub(crate) mixins: &'static [&'static Mixin<S>],
    /// In the order of installation, which a page can observe.
    pub(crate) members: &'static [Member<S>],
    pub(crate) live: LiveProperties,
}

impl<S: Style> Interface<S> {
    /// Its own members, then the members of its mixins.
    pub(crate) fn members(&'static self) -> impl Iterator<Item = &'static Member<S>> {
        self.members.iter().chain(self.mixins.iter().flat_map(|mixin| mixin.members))
    }

    /// The length of the constructor.
    pub(crate) fn length(&self) -> usize {
        self.constructor.map_or(0, |(signatures, _)| signatures.iter().map(Signature::required).min().unwrap_or(0))
    }

    /// Whether a global of this kind has the interface, or one member of it.
    pub(crate) fn exposed(&self, member: Option<&Member<S>>, global: Exposure, secure: bool) -> bool {
        self.exposed.includes(global)
            && (secure || !self.secure_context && !member.is_some_and(|member| member.secure_context))
            && member.and_then(|member| member.exposed).is_none_or(|exposed| exposed.includes(global))
    }
}

/// A member's place in the registry. Dispatch uses it instead of the name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct MemberNumber(u16);

impl MemberNumber {
    pub(crate) fn index(self) -> usize { usize::from(self.0) }
}

pub(crate) struct Entry<S: Style> {
    pub(crate) interface: &'static Interface<S>,
    pub(crate) member: &'static Member<S>,
    /// The name of the installed operation, or of the getter.
    pub(crate) operation: &'static str,
    /// The name of the setter, if assignment runs one.
    pub(crate) setter: Option<&'static str>,
}

/// Hashes the short names of members. It is not for names that a page chooses.
#[derive(Default)]
pub(crate) struct NameHasher(u64);

impl Hasher for NameHasher {
    fn finish(&self) -> u64 { self.0 ^ self.0 >> 32 }
    fn write(&mut self, bytes: &[u8]) {
        let mut mix = |word: u64| self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(0x517c_c1b7_2722_0a95);
        let (words, rest) = bytes.as_chunks::<8>();
        words.iter().for_each(|word| mix(u64::from_le_bytes(*word)));
        if !rest.is_empty() {
            let mut last = [0; 8];
            last[..rest.len()].copy_from_slice(rest);
            mix(u64::from_le_bytes(last));
        }
    }
    // The end mark of a string separates no two names that differ.
    fn write_u8(&mut self, _: u8) {}
}

type Names<V> = HashMap<&'static str, V, BuildHasherDefault<NameHasher>>;

/// The descriptions in use, with their members numbered.
pub(crate) struct Registry<S: Style> {
    interfaces: HashMap<&'static str, &'static Interface<S>>,
    entries: Vec<Entry<S>>,
    numbers: HashMap<(&'static str, &'static str), MemberNumber>,
    /// The member, and true for its setter.
    operations: Names<(MemberNumber, bool)>,
    members: Names<Vec<MemberNumber>>,
}

impl<S: Style> Registry<S> {
    /// Refuses faulty descriptions with a list of what is wrong.
    pub(crate) fn new(interfaces: &[&'static Interface<S>]) -> Result<Self, Vec<String>> {
        let mut registry = Self { interfaces: HashMap::new(), entries: Vec::new(), numbers: HashMap::new(), operations: Names::default(), members: Names::default() };
        let mut problems = Vec::new();
        for &interface in interfaces {
            let name = interface.name;
            if registry.interfaces.insert(name, interface).is_some() { problems.push(format!("{name}: described twice")); }
            if let Some((signatures, _)) = interface.constructor {
                let mut found = Vec::new();
                signature_problems(signatures, &mut found);
                problems.extend(found.into_iter().map(|problem| format!("{name}.constructor: {problem}")));
            }
            let namespace = matches!(interface.parent, Parent::Namespace);
            if namespace && interface.constructor.is_some() { problems.push(format!("{name}.constructor: a namespace has none")); }
            for member in interface.members() {
                let mut found = Vec::new();
                member.problems(&mut found);
                if namespace && member.place != Place::Constructor { found.push("a namespace has no prototype and no instance".into()); }
                let named = |part: &str| -> &'static str { Box::leak(format!("\0{name}.{part}{}", member.name).into_boxed_str()) };
                let (part, setter) = match member.kind {
                    Kind::Attribute { set, .. } => ("get.", matches!(set, Assignment::Run(_)).then(|| named("set."))),
                    _ => ("", None),
                };
                let operation = member.called.unwrap_or_else(|| named(part));
                match u16::try_from(registry.entries.len()).map(MemberNumber) {
                    Ok(number) => {
                        if registry.numbers.insert((name, member.name), number).is_some() { found.push("described twice".into()); }
                        else {
                            for (operation, sets) in [(Some(operation), false), (setter, true)] {
                                let Some(operation) = operation else { continue };
                                if registry.operations.insert(operation, (number, sets)).is_some() { found.push(format!("another member is called {operation:?}")); }
                            }
                        }
                        registry.members.entry(member.name).or_default().push(number);
                    }
                    Err(_) => found.push("too many members".into()),
                }
                registry.entries.push(Entry { interface, member, operation, setter });
                problems.extend(found.into_iter().map(|problem| format!("{name}.{}: {problem}", member.name)));
            }
        }
        for &interface in interfaces {
            let parent = match interface.parent { Parent::Described(parent) => parent.name, Parent::Named(name) => name, Parent::None | Parent::Namespace => continue };
            let described = matches!(interface.parent, Parent::Described(_));
            if described != registry.interfaces.contains_key(parent) {
                problems.push(format!("{}: {parent} is {}", interface.name, if described { "not registered" } else { "described now" }));
            }
        }
        if problems.is_empty() { Ok(registry) } else { Err(problems) }
    }

    pub(crate) fn interface(&self, name: &str) -> Option<&'static Interface<S>> { self.interfaces.get(name).copied() }

    /// The member that a property name reaches from an object of an interface.
    pub(crate) fn find(&self, interface: &str, member: &str) -> Option<MemberNumber> {
        let mut at = self.interface(interface)?;
        loop {
            if let Some(&number) = self.numbers.get(&(at.name, member)) { return Some(number); }
            let Parent::Described(parent) = at.parent else { return None };
            at = parent;
        }
    }

    /// Whether an object of one interface is also of the other.
    pub(crate) fn inherits(&self, interface: &str, ancestor: &str) -> bool {
        let mut at = self.interface(interface);
        while let Some(interface) = at {
            if interface.name == ancestor { return true; }
            at = match interface.parent { Parent::Described(parent) => Some(parent), Parent::Named(name) => return name == ancestor, Parent::None | Parent::Namespace => None };
        }
        false
    }

    /// The member that an installed operation runs, and whether it is the setter.
    pub(crate) fn operation(&self, operation: &str) -> Option<(MemberNumber, bool)> { self.operations.get(operation).copied() }

    /// The members with this name in all interfaces.
    pub(crate) fn members(&self, name: &str) -> &[MemberNumber] { self.members.get(name).map_or(&[], Vec::as_slice) }

    pub(crate) fn numbers(&self) -> impl Iterator<Item = MemberNumber> { (0..self.entries.len() as u16).map(MemberNumber) }

    pub(crate) fn entry(&self, number: MemberNumber) -> &Entry<S> { &self.entries[number.index()] }
}

#[cfg(test)]
#[path = "interface_description_tests.rs"]
mod tests;
