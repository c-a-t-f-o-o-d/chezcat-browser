//! Internal methods shared by the supported ordinary-object Proxy operations.
//! https://tc39.es/ecma262/#sec-proxy-object-internal-methods-and-internal-slots
use super::{Fault, Host, Ordinary, PropertyKey, Runtime, Value};

#[cfg(test)]
#[path = "object_builtin_tag_tests.rs"]
mod object_builtin_tag_tests;

#[cfg(test)]
#[path = "proxy_prototype_set_tests.rs"]
mod proxy_prototype_set_tests;

#[cfg(test)]
#[path = "proxy_deletion_tests.rs"]
mod proxy_deletion_tests;

#[cfg(test)]
#[path = "proxy_own_descriptor_tests.rs"]
mod proxy_own_descriptor_tests;

#[cfg(test)]
#[path = "proxy_integrity_tests.rs"]
mod proxy_integrity_tests;

#[cfg(test)]
#[path = "proxy_callable_keys_tests.rs"]
mod proxy_callable_keys_tests;

#[cfg(test)]
#[path = "proxy_callable_filter_tests.rs"]
mod proxy_callable_filter_tests;

#[cfg(test)]
#[path = "proxy_callable_enumerable_tests.rs"]
mod proxy_callable_enumerable_tests;

#[cfg(test)]
#[path = "proxy_callable_values_tests.rs"]
mod proxy_callable_values_tests;

#[cfg(test)]
#[path = "proxy_callable_assign_tests.rs"]
mod proxy_callable_assign_tests;

#[cfg(test)]
#[path = "proxy_callable_copy_tests.rs"]
mod proxy_callable_copy_tests;

#[cfg(test)]
#[path = "proxy_callable_descriptors_tests.rs"]
mod proxy_callable_descriptors_tests;

#[cfg(test)]
#[path = "proxy_callable_descriptor_map_tests.rs"]
mod proxy_callable_descriptor_map_tests;

#[cfg(test)]
#[path = "proxy_callable_integrity_query_tests.rs"]
mod proxy_callable_integrity_query_tests;

#[cfg(test)]
#[path = "proxy_callable_integrity_mutation_tests.rs"]
mod proxy_callable_integrity_mutation_tests;

#[cfg(test)]
#[path = "proxy_json_stringify_tests.rs"]
mod proxy_json_stringify_tests;

#[cfg(test)]
#[path = "proxy_json_reviver_tests.rs"]
mod proxy_json_reviver_tests;

#[cfg(test)]
#[path = "proxy_for_in_tests.rs"]
mod proxy_for_in_tests;

#[cfg(test)]
#[path = "proxy_for_in_prototype_tests.rs"]
mod proxy_for_in_prototype_tests;

#[cfg(test)]
#[path = "proxy_descriptor_input_tests.rs"]
mod proxy_descriptor_input_tests;

#[cfg(test)]
#[path = "proxy_object_tag_tests.rs"]
mod proxy_object_tag_tests;

#[cfg(test)]
#[path = "object_primitive_tag_tests.rs"]
mod object_primitive_tag_tests;

#[cfg(test)]
#[path = "object_locale_string_tests.rs"]
mod object_locale_string_tests;

#[cfg(test)]
#[path = "object_define_accessor_tests.rs"]
mod object_define_accessor_tests;

#[cfg(test)]
#[path = "object_accessor_lookup_tests.rs"]
mod object_accessor_lookup_tests;

#[cfg(test)]
#[path = "object_primitive_prototype_tests.rs"]
mod object_primitive_prototype_tests;

impl Runtime {
    // https://262.ecma-international.org/17.0/#sec-proxy-object-internal-methods-and-internal-slots-ownpropertykeys
    pub(super) fn reflect_proxy_own_keys(&mut self, proxy: usize, host: &mut dyn Host) -> Result<Value, Fault> {
        self.proxy_own_keys_result(proxy, None, host)
    }

    pub(super) fn proxy_own_keys_result(&mut self, proxy: usize, filter_symbols: Option<bool>, host: &mut dyn Host) -> Result<Value, Fault> {
        self.with_proxy_operation(proxy, &Value::Object(proxy), None, |runtime, target, handler| {
            let Some(keys) = runtime.proxy_checked_own_keys(target, handler, host)? else {
                if let Some(symbols) = filter_symbols {
                    let method = if symbols { "getOwnPropertySymbols" } else { "getOwnPropertyNames" };
                    return runtime.object_static(method, &[Value::Object(target)], host);
                }
                return runtime.reflect_own_keys(&[Value::Object(target)], host);
            };
            // Validate the complete list before the Object queries filter it.
            // Invalid entries or invariants cannot disappear with a key kind.
            let selected = |key: &&PropertyKey| filter_symbols.is_none_or(|symbols| symbols == matches!(key, PropertyKey::Symbol(_)));
            let result = runtime.new_object(Some(keys.iter().filter(selected).count()))?;
            runtime.push_transient_value(&Value::Object(result))?;
            for (index, key) in keys.iter().filter(selected).enumerate() {
                runtime.step()?;
                let value = runtime.proxy_key_value(key)?;
                runtime.set_property(result, index.to_string(), value)?;
            }
            Ok(Value::Object(result))
        })
    }

    // Called within with_proxy_operation: its marker owns the captured trap,
    // array-like result and Symbol roots through the caller's later callbacks.
    pub(super) fn proxy_checked_own_keys(&mut self, target: usize, handler: usize, host: &mut dyn Host) -> Result<Option<Vec<PropertyKey>>, Fault> {
        let Some(trap) = self.proxy_method(handler, "ownKeys", host)? else { return Ok(None); };
        self.push_transient_value(&trap)?;
        let list = self.call_value(trap, &[Value::Object(target)], Value::Object(handler), host)?;
        if !matches!(list, Value::Object(_) | Value::Function(_) | Value::Host(_)) {
            return Err(Fault::exception("TypeError", "Proxy ownKeys must return an array-like object."));
        }
        self.push_transient_value(&list)?;
        let length = self.read_reference(&PropertyKey::String("length".into()).reference(list.clone()), host)?;
        let number = self.binary_number(&length, host)?;
        let count = if number.is_nan() || number <= 0.0 { 0.0 }
            else { number.floor().min(9_007_199_254_740_991.0) };
        if count > self.limits.heap.object_properties as f64 || count > usize::MAX as f64 {
            return Err(Fault::new("Own-key reflection exceeds the property enumeration allowance."));
        }
        let count = count as usize;
        let mut keys = Vec::new();
        keys.try_reserve_exact(count).map_err(|_| Fault::new("Proxy ownKeys list reservation failed."))?;
        for index in 0..count {
            self.step()?;
            let value = self.read_reference(&PropertyKey::String(index.to_string()).reference(list.clone()), host)?;
            if !value.is_string() && !matches!(value, Value::Symbol(_)) {
                return Err(Fault::exception("TypeError", "Proxy ownKeys entries must be strings or Symbols."));
            }
            self.push_transient_value(&value)?;
            keys.push(self.property_key(value, host)?);
        }
        // Duplicate validation follows the complete list conversion: later
        // indexed getters still run when earlier valid entries repeat.
        let mut unique = std::collections::HashSet::new();
        unique.try_reserve(keys.len()).map_err(|_| Fault::new("Proxy ownKeys key reservation failed."))?;
        for key in &keys {
            self.step()?;
            if !unique.insert(key.clone()) {
                return Err(Fault::exception("TypeError", "Proxy ownKeys returned duplicate keys."));
            }
        }
        // Result getters can change both descriptors and extensibility.
        // Read current target invariants only after conversion completes.
        let closed = !self.object(target)?.extensible;
        let names = self.own_string_keys(target, false)?;
        let symbols = self.own_symbol_keys(target, false)?;
        let target_count = names.len().checked_add(symbols.len())
            .filter(|n| *n <= self.limits.heap.object_properties)
            .ok_or_else(|| Fault::new("Own-key reflection exceeds the property enumeration allowance."))?;
        for key in names.into_iter().map(|key| match key {
            super::StringKey::Scalar(name) => PropertyKey::String(name),
            super::StringKey::Units(name) => PropertyKey::StringUnits(name),
        }).chain(symbols.into_iter().map(PropertyKey::Symbol)) {
            self.step()?;
            let required = closed || self.stored_descriptor_property(target, &key)
                .is_some_and(|property| !property.configurable);
            if required && !unique.contains(&key) {
                return Err(Fault::exception("TypeError", "Proxy ownKeys omitted a protected target key."));
            }
        }
        if closed && target_count != keys.len() {
            return Err(Fault::exception("TypeError", "Proxy ownKeys added keys to a closed target."));
        }
        Ok(Some(keys))
    }

    // https://262.ecma-international.org/17.0/#sec-proxy-object-internal-methods-and-internal-slots-setprototypeof-v
    pub(super) fn proxy_set_prototype(
        &mut self,
        id: usize,
        prototype: Option<Ordinary>,
        host: &mut dyn Host,
    ) -> Result<bool, Fault> {
        let value = prototype.map_or(Value::Null, Ordinary::value);
        self.with_proxy_operation(id, &value, None, |runtime, target, handler| {
            let Some(trap) = runtime.proxy_method(handler, "setPrototypeOf", host)? else {
                return runtime.set_prototype_with_refusal(Ordinary::Object(target), prototype, false);
            };
            runtime.push_transient_value(&trap)?;
            let argument = runtime.copy_value(&value)?;
            let result = runtime.call_value(
                trap, &[Value::Object(target), argument], Value::Object(handler), host,
            )?;
            runtime.push_transient_value(&result)?;
            if !result.truthy() { return Ok(false); }
            runtime.step()?;
            let target = runtime.object(target)?;
            if !target.extensible && target.prototype != prototype {
                return Err(Fault::exception(
                    "TypeError", "Proxy setPrototypeOf disagrees with its closed target.",
                ));
            }
            Ok(true)
        })
    }

    // https://262.ecma-international.org/17.0/#sec-proxy-object-internal-methods-and-internal-slots-delete-p
    pub(super) fn proxy_delete_property(
        &mut self,
        id: usize,
        key: PropertyKey,
        keep_alive: &Value,
        host: &mut dyn Host,
    ) -> Result<bool, Fault> {
        self.with_proxy_operation(id, keep_alive, None, |runtime, target, handler| {
            let Some(trap) = runtime.proxy_method(handler, "deleteProperty", host)? else {
                return runtime.delete_reference_with_strict(
                    key.reference(Value::Object(target)), host, false,
                ).map(|value| value.truthy());
            };
            runtime.push_transient_value(&trap)?;
            let key_value = runtime.proxy_key_value(&key)?;
            let result = runtime.call_value(
                trap, &[Value::Object(target), key_value], Value::Object(handler), host,
            )?;
            runtime.push_transient_value(&result)?;
            if !result.truthy() { return Ok(false); }
            runtime.step()?;
            // Inspect the current own descriptor after the callback, without
            // reading its value or invoking an accessor. An absent own key is
            // allowed even if the callback has closed the target.
            if let Some(property) = runtime.stored_descriptor_property(target, &key) {
                if !property.configurable || !runtime.object(target)?.extensible {
                    return Err(Fault::exception(
                        "TypeError", "Proxy deleteProperty cannot hide this own property.",
                    ));
                }
            }
            Ok(true)
        })
    }

    pub(super) fn proxy_prevent_extensions(
        &mut self,
        id: usize,
        keep_alive: &Value,
        host: &mut dyn Host,
    ) -> Result<bool, Fault> {
        self.with_proxy_operation(id, keep_alive, None, |runtime, target, handler| {
            let Some(trap) = runtime.proxy_method(handler, "preventExtensions", host)? else {
                if runtime.object(target)?.window_named_properties{return Ok(false);}
                runtime.object_integrity("preventExtensions", &Value::Object(target))?;
                return Ok(true);
            };
            runtime.push_transient_value(&trap)?;
            let result = runtime.call_value(
                trap, &[Value::Object(target)], Value::Object(handler), host,
            )?;
            runtime.push_transient_value(&result)?;
            let result = result.truthy();
            runtime.step()?;
            if result && runtime.object(target)?.extensible {
                return Err(Fault::exception(
                    "TypeError", "Proxy preventExtensions left its target extensible.",
                ));
            }
            Ok(result)
        })
    }

    pub(super) fn proxy_is_extensible(
        &mut self,
        id: usize,
        keep_alive: &Value,
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        self.with_proxy_operation(id, keep_alive, None, |runtime, target, handler| {
            let Some(trap) = runtime.proxy_method(handler, "isExtensible", host)? else {
                return Ok(Value::Bool(runtime.object(target)?.extensible));
            };
            runtime.push_transient_value(&trap)?;
            let result = runtime.call_value(
                trap, &[Value::Object(target)], Value::Object(handler), host,
            )?;
            runtime.push_transient_value(&result)?;
            let result = result.truthy();
            runtime.step()?;
            if result != runtime.object(target)?.extensible {
                return Err(Fault::exception(
                    "TypeError", "Proxy isExtensible disagrees with its target.",
                ));
            }
            Ok(Value::Bool(result))
        })
    }

    // An unsupported internal method must stop before any ordinary algorithm
    // can enumerate, return a descriptor from, or change the wrapper's storage.
    pub(super) fn reject_unsupported_proxy_operation(
        &self,
        id: usize,
        operation: &str,
    ) -> Result<(), Fault> {
        if let Some(data) = self.object(id)?.proxy {
            if matches!(data, super::proxy_objects::ProxyData::Revoked) {
                return Err(Fault::exception("TypeError", "Proxy has been revoked."));
            }
            return Err(Fault::new(format!("Proxy {operation} is not implemented.")));
        }
        Ok(())
    }

    pub(super) fn prototype_with_host(
        &mut self,
        object: Ordinary,
        keep_alive: &Value,
        host: &mut dyn Host,
    ) -> Result<Option<Ordinary>, Fault> {
        let id = self.ordinary_id(object)?;
        if self.objects[id].proxy.is_none() {
            return Ok(self.objects[id].prototype);
        }
        self.with_proxy_operation(id, keep_alive, None, |runtime, target, handler| {
            let Some(trap) = runtime.proxy_method(handler, "getPrototypeOf", host)? else {
                return runtime.ordinary_prototype(Ordinary::Object(target));
            };
            runtime.push_transient_value(&trap)?;
            let result =
                runtime.call_value(trap, &[Value::Object(target)], Value::Object(handler), host)?;
            runtime.push_transient_value(&result)?;
            runtime.step()?;
            let prototype = match result {
                Value::Null => None,
                Value::Object(id) => Some(Ordinary::Object(id)),
                Value::Function(id) => Some(Ordinary::Function(id)),
                Value::Host(_) => {
                    return Err(Fault::new(
                        "Native host results of Proxy getPrototypeOf are not implemented.",
                    ))
                }
                _ => {
                    return Err(Fault::exception(
                        "TypeError",
                        "Proxy getPrototypeOf must return an object or null.",
                    ))
                }
            };
            let target = runtime.object(target)?;
            if !target.extensible && target.prototype != prototype {
                return Err(Fault::exception(
                    "TypeError",
                    "Proxy getPrototypeOf disagrees with a nonextensible target.",
                ));
            }
            Ok(prototype)
        })
    }

    pub(super) fn has_ordinary_key(
        &mut self,
        object: Ordinary,
        key: &PropertyKey,
        host: &mut dyn Host,
    ) -> Result<bool, Fault> {
        let owner = match key {
            PropertyKey::String(name) => self.property_dispatch_owner(object, name)?,
            PropertyKey::StringUnits(name) => self.units_dispatch_owner(object, name)?,
            PropertyKey::Symbol(symbol) => self.symbol_dispatch_owner(object, *symbol)?,
        };
        let Some(owner) = owner else { return Ok(false) };
        if self.objects[owner].proxy.is_none() {
            return Ok(true);
        }
        self.with_proxy_operation(
            owner,
            &Value::Undefined,
            None,
            |runtime, target, handler| {
                let Some(trap) = runtime.proxy_method(handler, "has", host)? else {
                    return runtime.has_ordinary_key(Ordinary::Object(target), key, host);
                };
                runtime.push_transient_value(&trap)?;
                let args = [Value::Object(target), runtime.proxy_key_value(key)?];
                let present = runtime
                    .call_value(trap, &args, Value::Object(handler), host)?
                    .truthy();
                runtime.step()?;
                if !present {
                    if let Some(own) = runtime.stored_descriptor_property(target, key) {
                        if !own.configurable || !runtime.objects[target].extensible {
                            return Err(Fault::exception(
                                "TypeError",
                                "Proxy has cannot hide this own target property.",
                            ));
                        }
                    }
                }
                Ok(present)
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NoHost;
    impl Host for NoHost {
        fn get(&mut self, _: u32, _: &str) -> Result<Value, String> {
            panic!("unexpected native get")
        }
        fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> {
            panic!("unexpected native set")
        }
        fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> {
            panic!("unexpected native call")
        }
    }

    #[test]
    fn proxy_operations_prototype_trap_is_live_and_respects_newly_fixed_target() {
        let mut runtime = Runtime::for_test();
        runtime.execute(r#"
            function A(){} function B(){}
            var base=A.prototype, alt=B.prototype, target=Object.create(base);
            var log='', parent={}, h=Object.create(parent), p=new Proxy(target,h);
            if(Object.getPrototypeOf(p)!==base || p.__proto__!==base || !(p instanceof A))throw 'forward';
            Object.defineProperty(parent,'getPrototypeOf',{configurable:true,get:function(){
                if(this!==h)throw 'getter receiver';log+='g';
                return function(t){if(this!==h||t!==target)throw 'trap args';log+='t';return alt;};
            }});
            if(Object.getPrototypeOf(p)!==alt || !(p instanceof B) ||
                !Object.prototype.isPrototypeOf.call(alt,p) || log!=='gtgtgt')throw 'live lineage';
            var child={};Object.setPrototypeOf(child,p);
            if(Object.getPrototypeOf(child)!==p || log!=='gtgtgt' || !(child instanceof B))throw 'indirect lineage';
            delete parent.getPrototypeOf;
            var marker={}, caught=0;
            h.getPrototypeOf=function(){throw marker;};
            try{Object.getPrototypeOf(p);}catch(e){if(e===marker)caught++;}
            h.getPrototypeOf=1;
            try{Object.getPrototypeOf(p);}catch(e){if(e.name==='TypeError')caught++;}
            h.getPrototypeOf=function(){return 1;};
            try{Object.getPrototypeOf(p);}catch(e){if(e.name==='TypeError')caught++;}
            h.getPrototypeOf=function(t){Object.preventExtensions(t);return null;};
            try{Object.getPrototypeOf(p);}catch(e){if(e.name==='TypeError')caught++;}
            h.getPrototypeOf=function(){return base;};
            if(caught!==4 || Object.getPrototypeOf(p)!==base)throw 'proxy prototype invariant';
            h.getPrototypeOf=null;
            if(Object.getPrototypeOf(p)!==base)throw 'null forwarding';
        "#, &mut NoHost).unwrap();
        assert!(runtime.transient_registration_is_empty());
    }

    #[test]
    fn proxy_operations_has_uses_real_keys_receivers_and_post_trap_invariants() {
        let mut runtime = Runtime::for_test();
        runtime.execute(r#"
            var k=Symbol('k'), t=Object.create({inherited:1}), hp={}, h=Object.create(hp);
            t[k]=4;t.x=1;var p=new Proxy(t,h), child=Object.create(p), log='';
            if(!(k in p)||!('inherited' in child)||('missing' in p))throw 'fallback';
            var observed;
            Object.defineProperty(hp,'has',{configurable:true,get:function(){
                if(this!==h)throw 'getter this';log+='g';return function(target,key){
                    if(this!==h||target!==t)throw 'trap args';log+='t';observed=key;
                    return key===k ? {} : 0;
                };
            }});
            if(!(k in child)||observed!==k||('x' in p)||observed!=='x'||log!=='gtgt')throw 'has trap';
            delete hp.has;
            var marker={},caught=0;
            h.has=function(){throw marker;};try{'x' in p;}catch(e){if(e===marker)caught++;}
            h.has=3;try{'x' in p;}catch(e){if(e.name==='TypeError')caught++;}
            h.has=function(target,key){Object.defineProperty(target,key,{configurable:false});return false;};
            try{k in p;}catch(e){if(e.name==='TypeError')caught++;}
            h.has=function(target){Object.preventExtensions(target);return false;};
            try{'x' in child;}catch(e){if(e.name==='TypeError')caught++;}
            if(('inherited' in p)||caught!==4)throw 'has invariant';
            h.has=null;if(!(k in p))throw 'null forwarding';
        "#, &mut NoHost).unwrap();
        assert!(runtime.transient_registration_is_empty());
    }

    #[test]
    fn proxy_operations_array_join_checks_inherited_synthetic_indices() {
        Runtime::for_test().execute(r#"
            var a=Array(2), calls='';
            var p=new Proxy({}, {get:function(t,k,r){
                if(r!==a)throw 'wrong receiver';
                calls+=k;return k==='0'?'left':'right';
            }});
            Object.setPrototypeOf(a,p);
            if(Array.prototype.join.call(a,'|')!=='left|right'||calls!=='01')throw 'inherited proxy indices';
        "#, &mut NoHost).unwrap();
    }

    #[test]
    fn proxy_operations_unsupported_paths_never_observe_or_mutate_wrapper_storage() {
        let mut runtime = Runtime::for_test();
        runtime
            .execute(
                "var k=Symbol(), t={x:1,0:7,length:1}, h={ownKeys:function(){throw 'unsupported trap was invoked';},getOwnPropertyDescriptor:function(){throw 'unsupported trap was invoked';},defineProperty:function(){throw 'unsupported trap was invoked';}}, p=new Proxy(t,h);t[k]=3;",
                &mut NoHost,
            )
            .unwrap();
        for (expression, operation) in [
            ("Object.hasOwn(p,'x')", "getOwnPropertyDescriptor"),
            (
                "Object.prototype.propertyIsEnumerable.call(p,k)",
                "getOwnPropertyDescriptor",
            ),
            (
                "Object.getOwnPropertyDescriptor(p,'x')",
                "getOwnPropertyDescriptor",
            ),
            (
                "Object.getOwnPropertyDescriptor(p,k)",
                "getOwnPropertyDescriptor",
            ),
            ("Object.defineProperty(p,'x',{value:5})", "defineProperty"),
            (
                "Object.defineProperties(p,{newKey:{value:1}})",
                "defineProperty",
            ),
            ("Object.defineProperty(p,k,{value:5})", "defineProperty"),
        ] {
            runtime.begin_job();
            let error = runtime.execute(expression, &mut NoHost).unwrap_err();
            assert!(
                error.contains(if operation == "defineProperty" { "unsupported trap was invoked" } else { "Proxy getOwnPropertyDescriptor" }),
                "{expression}: {error}"
            );
            assert!(runtime.transient_registration_is_empty(), "{expression}");
        }
        runtime.begin_job();
        runtime.execute(r#"
            var caught;try{for(var key in p)throw 'unexpected enumeration body';}catch(e){caught=e;}
            if(caught!=='unsupported trap was invoked')throw 'for-in ownKeys abrupt completion';
            for(var query of [Object.getOwnPropertyNames,Object.getOwnPropertySymbols,Object.keys,Object.values,Object.entries,Object.getOwnPropertyDescriptors]){
                var caught;try{query(p);}catch(e){caught=e;}
                if(caught!=='unsupported trap was invoked')throw 'callable key filtering abrupt completion';
            }
            var caught;try{Object.assign({},p);}catch(e){caught=e;}
            if(caught!=='unsupported trap was invoked')throw 'assign callable ownKeys abrupt completion';
            caught=undefined;try{var copy={...p};}catch(e){caught=e;}
            if(caught!=='unsupported trap was invoked')throw 'spread callable ownKeys abrupt completion';
            caught=undefined;try{JSON.stringify(p);}catch(e){caught=e;}
            if(caught!=='unsupported trap was invoked')throw 'JSON callable ownKeys abrupt completion';
            var fixedQuery=new Proxy(Object.preventExtensions({}),h);
            for(var query of [Object.isSealed,Object.isFrozen]){
                caught=undefined;try{query(fixedQuery);}catch(e){caught=e;}
                if(caught!=='unsupported trap was invoked')throw 'integrity query ownKeys abrupt completion';
            }
            for(var mutation of [Object.seal,Object.freeze]){
                caught=undefined;try{mutation(new Proxy({},h));}catch(e){caught=e;}
                if(caught!=='unsupported trap was invoked')throw 'integrity mutation ownKeys abrupt completion';
            }
            delete h.getOwnPropertyDescriptor;
            if(!Object.hasOwn(p,'x') || Object.getOwnPropertyDescriptor(p,k).value!==3)throw 'nullish forwarding';
            if(t.x!==1||t[k]!==3||t[0]!==7||t.length!==1||!Object.isExtensible(t)||
                Object.getPrototypeOf(t)!==Object.prototype||Object.hasOwn(t,'newKey'))throw 'target changed';
            if(p.valueOf()!==p||Object.is(p,t)||Array.isArray(p))throw 'identity';
            if(JSON.stringify(p,['x'])!=='{"x":1}')throw 'listed get';
        "#, &mut NoHost).unwrap();
        let id = runtime
            .objects
            .iter()
            .position(|object| object.proxy.is_some())
            .unwrap();
        let wrapper = &runtime.objects[id];
        assert!(wrapper.properties.is_empty() && wrapper.symbol_properties.is_empty());
        assert!(wrapper.extensible && wrapper.prototype.is_none());
    }
}
