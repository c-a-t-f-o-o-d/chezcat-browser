//! Streams queuing strategy Web IDL interfaces and per-realm size algorithms.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Count,
    ByteLength,
}

impl Kind {
    fn index(self) -> usize {
        match self {
            Self::Count => 0,
            Self::ByteLength => 1,
        }
    }

    fn name(self) -> &'static str {
        intrinsic_realms::STREAM_STRATEGY_GLOBALS[self.index()]
    }
}

pub(super) struct Data {
    kind: Kind,
    high_water_mark: f64,
}

#[derive(Default)]
pub(super) struct Roots {
    prototypes: [Option<usize>; 2],
    size_functions: [Option<usize>; 2],
}

impl Roots {
    pub(super) fn reachability_edges(&self, add: &mut impl FnMut(function_reachability::Edge)) {
        for prototype in self.prototypes.into_iter().flatten() {
            add(function_reachability::Edge::Object(prototype));
        }
        for size in self.size_functions.into_iter().flatten() {
            add(function_reachability::Edge::Function(size));
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Op {
    Constructor(Kind),
    HighWaterMark(Kind),
    GetSize(Kind),
    Size(Kind),
}

impl Op {
    pub(super) fn arity(self) -> usize {
        usize::from(matches!(self, Self::Constructor(_) | Self::Size(Kind::ByteLength)))
    }
}

impl Runtime {
    pub(super) fn initialize_stream_queuing_strategies(&mut self) -> Result<(), Fault> {
        let mut roots = Roots::default();
        for kind in [Kind::Count, Kind::ByteLength] {
            let name = kind.name();
            let prototype = self.new_object(None)?;
            self.store_symbol_property(
                prototype,
                self.symbol_to_string_tag.unwrap(),
                Value::String(name.into()),
                Some((false, false, true)),
            )?;
            for (name, getter, operation) in [
                ("highWaterMark", "get highWaterMark", Op::HighWaterMark(kind)),
                ("size", "get size", Op::GetSize(kind)),
            ] {
                let Value::Function(get) = self.native_function(Builtin::StreamStrategy(operation), getter)?
                else {
                    unreachable!()
                };
                self.store_accessor_property(
                    prototype,
                    name.into(),
                    Accessors { get: Some(get), set: None },
                    (true, true),
                )?;
            }
            let constructor = self.native_function(Builtin::StreamStrategy(Op::Constructor(kind)), name)?;
            self.put_binding(self.global_environment, name.into(), Some(constructor), Declaration::Var, false)?;
            self.constructor_prototype(name, Value::Object(prototype))?;

            let Value::Function(size) = self.native_function(Builtin::StreamStrategy(Op::Size(kind)), "size")?
            else {
                unreachable!()
            };
            roots.prototypes[kind.index()] = Some(prototype);
            roots.size_functions[kind.index()] = Some(size);
        }
        self.stream_strategy_roots = roots;
        Ok(())
    }

    pub(super) fn construct_stream_strategy(
        &mut self,
        kind: Kind,
        args: &[Value],
        new_target: Option<usize>,
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        self.check_native_call_stack("Streams queuing strategy constructor")?;
        self.call_depth += 1;
        let result = (|| {
            let init = args.first().unwrap_or(&Value::Undefined);
            if !matches!(init, Value::Object(_) | Value::Function(_) | Value::Host(_)) {
                return Err(Fault::exception("TypeError", "A QueuingStrategyInit dictionary is required."));
            }
            let mark = self.read_property(init, "highWaterMark", host)?;
            if matches!(mark, Value::Undefined) {
                return Err(Fault::exception("TypeError", "highWaterMark is required."));
            }
            let primitive = self.primitive_with_hint(mark, false, host)?;
            self.work(primitive.bytes())?;
            let high_water_mark = primitive.script_number()?;
            let prototype = self.deferred_instance_prototype(new_target, kind.name(), |runtime| {
                runtime.stream_strategy_roots.prototypes[kind.index()].map(Ordinary::Object)
            }, host)?;

            let bytes = std::mem::size_of::<Data>();
            self.work(bytes)?;
            let retained = self.value_bytes.checked_add(bytes)
                .filter(|&bytes| bytes <= self.limits.heap.retained_values)
                .ok_or_else(|| Fault::new("Streams queuing strategy retained-value limit reached."))?;
            let object = self.new_object(None)?;
            self.objects[object].prototype = prototype;
            self.objects[object].stream_strategy = Some(Box::new(Data { kind, high_water_mark }));
            self.value_bytes = retained;
            Ok(Value::Object(object))
        })();
        self.call_depth -= 1;
        result
    }

    pub(super) fn stream_strategy_builtin(
        &mut self,
        operation: Op,
        args: &[Value],
        this: Value,
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        match operation {
            Op::Constructor(_) => Err(Fault::exception("TypeError", "Streams queuing strategy constructors require new.")),
            Op::Size(Kind::Count) => Ok(Value::Number(1.0)),
            Op::Size(Kind::ByteLength) => {
                let chunk = args.first().unwrap_or(&Value::Undefined);
                Self::require_property_receiver(chunk)?;
                self.read_property(chunk, "byteLength", host)
            }
            Op::HighWaterMark(kind) | Op::GetSize(kind) => {
                let incompatible = || Fault::exception("TypeError", "Streams queuing strategy getter has an incompatible receiver.");
                let Value::Object(object) = this else { return Err(incompatible()); };
                let data = self.object(object)?.stream_strategy.as_deref()
                    .filter(|data| data.kind == kind).ok_or_else(incompatible)?;
                if matches!(operation, Op::HighWaterMark(_)) {
                    return Ok(Value::Number(data.high_water_mark));
                }
                let realm = self.objects[object].realm;
                self.with_intrinsic_realm(realm, |runtime| {
                    let id = runtime.stream_strategy_roots.size_functions[kind.index()]
                        .ok_or_else(|| Fault::new("The realm's queuing strategy size function is unavailable."))?;
                    Ok(Value::Function(id))
                })
            }
        }
    }
}
