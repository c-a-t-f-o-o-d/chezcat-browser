//! Scopes whose names are the properties of an object: the body of `with`,
//! and the element, the form and the document around an event handler attribute.
//! https://tc39.es/ecma262/#sec-object-environment-records
use super::*;

/// The binding that holds the object. No name in a script is empty.
const OBJECT: &str = "";

impl Runtime {
    /// Make a scope for an object. The caller has checked that it is one.
    pub(super) fn new_object_scope(&mut self, parent: usize, object: Value) -> Result<usize, Fault> {
        self.ensure_global_intrinsics("Symbol")?;
        let scope = self.new_environment(parent, false)?;
        if let Err(error) = self.put_binding(scope, OBJECT.into(), Some(object), Declaration::Const, false) {
            self.release_environment(scope);
            return Err(error);
        }
        self.environment_mut(scope).object = true;
        Ok(scope)
    }

    /// The scope that `with` makes for a value.
    /// https://tc39.es/ecma262/#sec-with-statement-runtime-semantics-evaluation
    pub(super) fn with_scope(&mut self, parent: usize, value: Value) -> Result<usize, Fault> {
        let object = match value {
            Value::Object(_) | Value::Function(_) | Value::Host(_) => value,
            Value::Undefined | Value::Null => return Err(Fault::exception("TypeError", "The object of with cannot be null or undefined.")),
            primitive => self.box_primitive(primitive)?,
        };
        let marker = self.root_marker();
        let scope = self.push_transient_value(&object).and_then(|()| self.new_object_scope(parent, object));
        self.restore_root_marker(marker);
        scope
    }

    /// The object of a scope, or `None` for a scope with bindings of its own.
    pub(super) fn scope_object(&self, scope: usize) -> Option<Value> {
        let scope = self.environment(scope);
        scope.object.then(|| scope.bindings[OBJECT].value.clone().expect("object of a scope"))
    }

    pub(super) fn is_object_scope(&self, scope: usize) -> bool { self.environment(scope).object }

    fn scope_object_has(&mut self, object: &Value, name: &str, host: &mut dyn Host) -> Result<bool, Fault> {
        self.has_property_value(Value::String(name.into()), object.clone(), host).map(|found| found.truthy())
    }

    /// https://tc39.es/ecma262/#sec-object-environment-records-hasbinding-n
    pub(super) fn object_scope_has(&mut self, scope: usize, name: &str, host: &mut dyn Host) -> Result<bool, Fault> {
        let object = self.scope_object(scope).expect("object scope");
        if !self.scope_object_has(&object, name, host)? { return Ok(false); }
        let Some(key) = self.symbol_unscopables else { return Ok(true) };
        let hidden = self.get_symbol_property(object, key, host)?;
        if !matches!(hidden, Value::Object(_) | Value::Function(_) | Value::Host(_)) { return Ok(true); }
        let marker = self.root_marker();
        let hidden = self.push_transient_value(&hidden).and_then(|()| self.read_property(&hidden, name, host));
        self.restore_root_marker(marker);
        hidden.map(|hidden| !hidden.truthy())
    }

    /// Whether the object still has a name that was found in it before.
    fn object_scope_keeps(&mut self, object: &Value, name: &str, host: &mut dyn Host) -> Result<bool, Fault> {
        let found = self.scope_object_has(object, name, host)?;
        if !found && self.strict {
            return Err(Fault::exception("ReferenceError", format!("{name} is not defined.")));
        }
        Ok(found)
    }

    /// https://tc39.es/ecma262/#sec-object-environment-records-getbindingvalue-n-s
    pub(super) fn object_scope_get(&mut self, object: Value, name: &str, host: &mut dyn Host) -> Result<Value, Fault> {
        if self.object_scope_keeps(&object, name, host)? { self.read_property(&object, name, host) } else { Ok(Value::Undefined) }
    }

    /// https://tc39.es/ecma262/#sec-object-environment-records-setmutablebinding-n-v-s
    pub(super) fn object_scope_set(&mut self, object: Value, name: &str, value: Value, host: &mut dyn Host) -> Result<(), Fault> {
        self.object_scope_keeps(&object, name, host)?;
        self.write_reference(Reference::Property(object, name.into()), value, host)
    }

    /// The function of a call by name, with the object of the scope that has
    /// it as a property. `None` means that no scope around the call has an
    /// object. The scopes are asked once.
    pub(super) fn object_scope_callee(&mut self, name: &str, env: usize, host: &mut dyn Host) -> Result<Option<(Option<Value>, Value)>, Fault> {
        let mut scope = Some(env);
        while let Some(id) = scope {
            let current = self.environment(id);
            if current.object {
                let Some(found) = self.resolve(env, name, host)? else {
                    return self.read_global_name(name, host).map(|function| Some((None, function)));
                };
                let Some(object) = self.scope_object(found) else {
                    return self.read_binding(found, name, host).map(|function| Some((None, function)));
                };
                let marker = self.root_marker();
                let function = self.push_transient_value(&object).and_then(|()| self.object_scope_get(object.clone(), name, host));
                self.restore_root_marker(marker);
                return function.map(|function| Some((Some(object), function)));
            }
            scope = current.parent;
        }
        Ok(None)
    }
}

impl Runtime {
    /// The function of a call by name whose arguments wait. A method of the
    /// object of a scope is bound to it, since only the function is kept.
    pub(super) fn waiting_callee(&mut self, program: &Rc<Program>, callee: ExprId, env: usize, this: &Value, host: &mut dyn Host) -> Result<Value, Fault> {
        if let ExprKind::Name(name) = &program.exprs[callee].kind {
            if name != "eval" {
                if let Some((receiver, function)) = self.object_scope_callee(name, env, host)? {
                    return match (receiver, function) {
                        (Some(receiver), Value::Function(id)) => self.bind_function(id, &[receiver], host),
                        (_, function) => Ok(function),
                    };
                }
            }
        }
        self.eval(program, callee, env, this, host)
    }
}

#[cfg(test)]
#[path = "object_scopes_tests.rs"]
mod tests;
