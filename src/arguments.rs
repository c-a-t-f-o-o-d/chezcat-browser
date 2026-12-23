//! Original arguments objects for simple and identifier-rest parameter lists.
//! Values are retained lazily, so calls that never read arguments allocate no
//! object. Sloppy parameter mappings share the actual environment binding;
//! strict and rest-list arguments are independent, with a throwing callee slot.
//! https://tc39.es/ecma262/#sec-arguments-exotic-objects

use super::{
    Builtin, Declaration, Fault, NativeGetter, Ordinary, Program, Runtime, StmtKind, Value,
};
use std::collections::{BTreeMap, HashSet};

pub(super) struct Pending {
    function: usize,
    unmapped: bool,
    values: Vec<Value>,
}

impl Pending {
    pub(super) fn reachability_cost(&self) -> usize { self.values.len() + 1 }

    pub(super) fn reachability_edges(&self, add: &mut impl FnMut(super::function_reachability::Edge)) {
        use super::function_reachability::Edge;
        add(Edge::Function(self.function));
        for value in &self.values { Edge::value(value, add); }
    }

    pub(super) fn bytes(&self) -> usize {
        self.values.iter().map(Value::bytes).sum()
    }
}

pub(super) struct Data {
    pub(super) environment: usize,
    pub(super) mapped: BTreeMap<String, String>,
}

impl Runtime {
    pub(super) fn prepare_arguments(
        &mut self,
        environment: usize,
        callee: usize,
        program: &Program,
        template: usize,
        values: &[Value],
        has_parameter_expressions: bool,
    ) -> Result<(), Fault> {
        let function = &program.templates[template];
        // A named arguments parameter suppresses the implicit binding, including
        // a rest binding. Arrows keep their outer arguments binding.
        if function.arrow {
            return Ok(());
        }
        for p in &function.params {
            let shadows = match &program.patterns[p.pattern].kind {
                super::binding_patterns::Kind::Name(name) => {
                    // Match the pattern walk's charges without allocating a list of one name.
                    self.work_as(std::mem::size_of::<super::binding_patterns::Pattern>(),
                        super::WorkKind::PatternPreparation)?;
                    self.work_as(name.len(), super::WorkKind::PatternPreparation)?;
                    name == "arguments"
                }
                _ => program
                    .pattern_names_with_work(p.pattern, |n| self.work_as(n, super::WorkKind::PatternPreparation))?
                    .iter()
                    .any(|name| name == "arguments"),
            };
            if shadows {
                return Ok(());
            }
        }
        let body = if has_parameter_expressions {
            &[][..]
        } else {
            function.body.as_slice()
        };
        for &statement in body {
            self.step()?;
            if match &program.stmts[statement].kind {
                StmtKind::Function(name, _) => name == "arguments",
                StmtKind::Declare(Declaration::Let | Declaration::Const, names) => {
                    let mut found = false;
                    for (pattern, _) in names {
                        found |= program
                            .pattern_names_with_work(*pattern, |n| self.work_as(n, super::WorkKind::PatternPreparation))?
                            .iter()
                            .any(|name| name == "arguments");
                    }
                    found
                }
                _ => false,
            } {
                return Ok(());
            }
        }
        let bytes = values.iter().map(Value::bytes).sum::<usize>();
        if self.value_bytes.saturating_add(bytes) > self.limits.heap.retained_values {
            return Err(Fault::new(format!("Retained value limit reached ({} bytes).", self.limits.heap.retained_values)));
        }
        self.work_as(bytes, super::WorkKind::ArgumentCapture)?;
        let unmapped = function.strict || function.non_simple(program);
        if !unmapped {
            // Prepay mapping work at entry even if the object is never observed.
            for parameter in function.params.iter().rev() {
                let name = program.pattern_name(parameter.pattern).expect("simple parameter name");
                self.work_as(name.len(), super::WorkKind::PatternPreparation)?;
            }
        }
        self.put_binding(
            environment,
            "arguments".into(),
            Some(Value::Undefined),
            if function.strict {
                Declaration::Const
            } else {
                Declaration::Var
            },
            false,
        )?;
        self.environment_mut(environment).arguments = Some(Pending {
            function: callee,
            unmapped,
            values: values.to_vec(),
        });
        self.value_bytes += bytes;
        Ok(())
    }

    pub(super) fn materialize_arguments(&mut self, environment: usize) -> Result<(), Fault> {
        let pending = self
            .environment(environment)
            .arguments
            .as_ref()
            .ok_or_else(|| Fault::new("Invalid pending arguments object."))?;
        let length = pending.values.len();
        let mut mapped = BTreeMap::new();
        if !pending.unmapped && length != 0 {
            // Pending retains a reachability edge to the original callee, so even
            // a closure reading arguments after return uses the same formals.
            let Some(super::Function::Script { program, template, .. }) =
                self.functions.get(pending.function)
            else {
                return Err(Fault::new("Invalid pending arguments function."));
            };
            let mut seen = HashSet::new();
            for (index, parameter) in program.templates[*template].params.iter().enumerate().rev() {
                let name = program.pattern_name(parameter.pattern).expect("simple parameter name");
                // A missing last occurrence still shadows all earlier duplicates.
                if seen.insert(name) && index < length {
                    mapped.insert(index.to_string(), name.to_owned());
                }
            }
        }
        // Allocation can collect objects. Leave the pending values and callee
        // reachable from their environment until the new slot is available.
        let id = self.new_object(None)?;
        let pending = self.environment_mut(environment).arguments.take()
            .expect("object allocation preserves the pending arguments");
        self.value_bytes -= pending.bytes();
        for (index, value) in pending.values.into_iter().enumerate() {
            self.set_property(id, index.to_string(), value)?;
        }
        self.store_property(
            id,
            "length".into(),
            Value::Number(length as f64),
            Some((false, true, true)),
        )?;
        if pending.unmapped {
            let thrower = self.arguments_thrower()?;
            self.store_property(id, "callee".into(), thrower, Some((false, false, false)))?;
            self.objects[id]
                .properties
                .get_mut("callee")
                .unwrap()
                .getter = Some(NativeGetter::ArgumentsCallee);
        } else {
            self.store_property(
                id,
                "callee".into(),
                Value::Function(pending.function),
                Some((false, true, true)),
            )?;
        }
        self.store_symbol_property(
            id,
            self.symbol_iterator.unwrap(),
            self.arguments_iterator_method(),
            Some((false, true, true)),
        )?;
        if !mapped.is_empty() {
            self.capture_environment(environment);
            self.mark_environment_root_object(id);
        }
        self.objects[id].arguments = Some(Data {
            environment,
            mapped,
        });
        let kind = self.environment(environment).bindings["arguments"].kind;
        self.put_binding(
            environment,
            "arguments".into(),
            Some(Value::Object(id)),
            kind,
            true,
        )
    }

    pub(super) fn arguments_thrower(&mut self) -> Result<Value, Fault> {
        if let Some(function) = self.arguments_thrower {
            return Ok(Value::Function(function));
        }
        let value = self.native_function(Builtin::ThrowTypeError, "")?;
        let Value::Function(function) = value else {
            unreachable!()
        };
        let properties = self.ordinary_id(Ordinary::Function(function))?;
        let object = &mut self.objects[properties];
        object.extensible = false;
        for property in object.properties.values_mut() {
            property.configurable = false;
        }
        self.arguments_thrower = Some(function);
        Ok(value)
    }

    pub(super) fn mapped_argument(&self, id: usize, name: &str) -> Option<(usize, String)> {
        let data = self.objects.get(id)?.arguments.as_ref()?;
        data.mapped
            .get(name)
            .map(|binding| (data.environment, binding.clone()))
    }

    pub(super) fn disconnect_arguments(&mut self, id: usize) -> Result<(), Fault> {
        let Some(data) = self.objects[id].arguments.as_ref() else {
            return Ok(());
        };
        let environment = data.environment;
        let names = data
            .mapped
            .iter()
            .map(|(key, name)| (key.clone(), name.clone()))
            .collect::<Vec<_>>();
        for (key, name) in names {
            let value = self.binding_value(environment, &name)?;
            self.set_property(id, key, value)?;
        }
        self.objects[id].arguments.as_mut().unwrap().mapped.clear();
        Ok(())
    }
}
