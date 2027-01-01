//! Reflect lookup and assignment keep the target and receiver distinct.
use super::*;

#[cfg(test)]
#[path = "proxy_reflect_keys_tests.rs"]
mod proxy_keys_tests;

#[cfg(test)]
#[path = "reflect_construct_tests.rs"]
mod construct_tests;

#[cfg(test)]
#[path = "reflect_array_construct_tests.rs"]
mod array_construct_tests;

#[cfg(test)]
#[path = "reflect_set_tests.rs"]
mod set_tests;
#[cfg(test)]
#[path = "reflect_get_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "reflect_extensibility_tests.rs"]
mod extensibility_tests;

#[cfg(test)]
#[path = "reflect_prototype_tests.rs"]
mod prototype_tests;

#[cfg(test)]
#[path = "reflect_set_prototype_tests.rs"]
mod set_prototype_tests;

#[cfg(test)]
#[path = "reflect_own_descriptor_tests.rs"]
mod own_descriptor_tests;

#[cfg(test)]
#[path = "reflect_has_tests.rs"]
mod has_tests;

#[cfg(test)]
#[path = "reflect_delete_tests.rs"]
mod delete_tests;

#[cfg(test)]
#[path = "reflect_apply_tests.rs"]
mod apply_tests;

#[cfg(test)]
#[path = "reflect_define_property_tests.rs"]
mod define_property_tests;

impl Runtime {
    pub(super) fn initialize_reflect(&mut self) -> Result<(), Fault> {
        let object = self.new_object(None)?;
        self.prototype_method(object, "defineProperty", Builtin::ReflectDefineProperty)?;
        self.prototype_method(object, "get", Builtin::ReflectGet)?;
        self.prototype_method(object, "set", Builtin::ReflectSet)?;
        self.prototype_method(object, "ownKeys", Builtin::ReflectOwnKeys)?;
        self.prototype_method(object, "isExtensible", Builtin::ReflectIsExtensible)?;
        self.prototype_method(object, "preventExtensions", Builtin::ReflectPreventExtensions)?;
        self.prototype_method(object, "getPrototypeOf", Builtin::ReflectGetPrototypeOf)?;
        self.prototype_method(object, "getOwnPropertyDescriptor", Builtin::ReflectGetOwnPropertyDescriptor)?;
        self.prototype_method(object, "setPrototypeOf", Builtin::ReflectSetPrototypeOf)?;
        self.prototype_method(object, "has", Builtin::ReflectHas)?;
        self.prototype_method(object, "deleteProperty", Builtin::ReflectDeleteProperty)?;
        self.prototype_method(object, "apply", Builtin::ReflectApply)?;
        self.prototype_method(object, "construct", Builtin::ReflectConstruct)?;
        let tag = self
            .symbol_to_string_tag
            .expect("initialized well-known symbols");
        self.store_symbol_property(
            object,
            tag,
            Value::String("Reflect".into()),
            Some((false, false, true)),
        )?;
        self.put_binding(
            self.global_environment,
            "Reflect".into(),
            Some(Value::Object(object)),
            Declaration::Var,
            false,
        )?;
        Ok(())
    }

    // https://262.ecma-international.org/17.0/#sec-reflect.construct
    pub(super) fn reflect_construct(&mut self,args:&[Value],host:&mut dyn Host)->Result<Value,Fault> {
        let target=args.first().unwrap_or(&Value::Undefined);
        if !self.from_constructor(target)? {
            return Err(Fault::exception("TypeError","Reflect.construct requires a constructor target."));
        }
        let new_target=args.get(2).unwrap_or(target);
        if args.len()>2 && !self.from_constructor(new_target)? {
            return Err(Fault::exception("TypeError","Reflect.construct requires a constructor newTarget."));
        }
        let Value::Function(new_target_id)=new_target else {unreachable!()};
        self.reflect_construct_target_supported(target,*new_target_id)?;
        let list=args.get(1).unwrap_or(&Value::Undefined);
        if !matches!(list,Value::Object(_)|Value::Function(_)|Value::Host(_)) {
            return Err(Fault::exception("TypeError","Reflect.construct requires an object argument list."));
        }
        let target=self.copy_value(target)?;
        let new_target=self.copy_value(new_target)?;
        let Value::Function(new_target)=new_target else {unreachable!()};
        let arguments=self.apply_arguments(list,host)?;
        self.construct_value_with_target(target,&arguments,Some(new_target),host)
    }

    // Some existing native constructors do not consume a distinct newTarget.
    // Keep those paths explicitly refused instead of returning a wrong brand
    // or prototype. Resolve bound substitution without invoking author code.
    fn reflect_construct_target_supported(&mut self,target:&Value,mut new_target:usize)->Result<(),Fault> {
        let Value::Function(mut target)=*target else {unreachable!()};
        loop {
            self.step()?;
            match self.functions.get(target) {
                Some(Function::Bound(bound))=>{
                    if new_target==target {new_target=bound.target;}
                    target=bound.target;
                }
                Some(Function::Script{..} | Function::Host{method:"Document",constructible:true,..})=>return Ok(()),
                Some(Function::Native(Builtin::Blob(blob_api::Op::Constructor | blob_api::Op::FileConstructor)))=>return Ok(()),
                Some(Function::Native(Builtin::MediaSource(media_source::Op::Constructor)))=>return Ok(()),
                Some(Function::Native(Builtin::FetchBodyStream(fetch_body_stream::Op::ReaderConstructor(_))))
                | Some(Function::Native(Builtin::StreamStrategy(stream_queuing_strategies::Op::Constructor(_))))
                | Some(Function::Native(Builtin::WritableStream(writable_stream::Op::Stream | writable_stream::Op::Writer
                    | writable_stream::Op::Transform(writable_stream::TransformOp::Constructor))))=>return Ok(()),
                Some(Function::Native(Builtin::FormData(form_data_api::Op::Constructor)))=>return Ok(()),
                Some(Function::Native(
                    Builtin::Described(engine_interface_tables::Described::Constructor(_))
                    | Builtin::Request(request_api::Op::Constructor)
                    | Builtin::Response(response_api::Op::Constructor)
                )) => return Ok(()),
                Some(Function::Native(Builtin::Array|Builtin::Number|Builtin::RegExp|Builtin::Error(_)|Builtin::Promise(promises::Op::AggregateError)|Builtin::Collection(collections::Op::Constructor(_))|Builtin::AsyncFunction|Builtin::GeneratorFunction))=>return Ok(()),
                Some(_) if new_target==target=>return Ok(()),
                _=>return Err(Fault::new("This native constructor's alternate newTarget is not implemented.")),
            }
        }
    }

    pub(super) fn reflect_apply(&mut self,args:&[Value],host:&mut dyn Host)->Result<Value,Fault> {
        let target=args.first().unwrap_or(&Value::Undefined);
        if !matches!(target,Value::Function(_)) {
            return Err(Self::not_callable_fault(target));
        }
        let list=args.get(2).unwrap_or(&Value::Undefined);
        if !matches!(list,Value::Object(_)|Value::Function(_)|Value::Host(_)) {
            return Err(Fault::exception("TypeError","Reflect.apply requires an object argument list."));
        }
        let target=self.copy_value(target)?;
        let receiver=self.copy_value(args.get(1).unwrap_or(&Value::Undefined))?;
        let arguments=self.apply_arguments(list,host)?;
        self.call_value(target,&arguments,receiver,host)
    }

    pub(super) fn reflect_delete_property(&mut self,args:&[Value],host:&mut dyn Host)->Result<Value,Fault> {
        let target=args.first().unwrap_or(&Value::Undefined);
        if !matches!(target,Value::Object(_)|Value::Function(_)|Value::Host(_)) {
            return Err(Fault::exception("TypeError","Reflect.deleteProperty requires an object target."));
        }
        let target=self.copy_value(target)?;
        let key=self.copy_value(args.get(1).unwrap_or(&Value::Undefined))?;
        self.delete_reference_with_strict(Reference::ComputedProperty(target,key),host,false)
    }

    pub(super) fn reflect_has(&mut self,args:&[Value],host:&mut dyn Host)->Result<Value,Fault> {
        let target=args.first().unwrap_or(&Value::Undefined);
        if !matches!(target,Value::Object(_)|Value::Function(_)|Value::Host(_)) {
            return Err(Fault::exception("TypeError","Reflect.has requires an object target."));
        }
        let target=self.copy_value(target)?;
        let key=self.copy_value(args.get(1).unwrap_or(&Value::Undefined))?;
        self.has_property_value(key,target,host)
    }

    pub(super) fn reflect_get_prototype_of(&mut self,args:&[Value],host:&mut dyn Host)->Result<Value,Fault> {
        if !matches!(args.first(),Some(Value::Object(_)|Value::Function(_)|Value::Host(_))) {
            return Err(Fault::exception("TypeError","Reflect.getPrototypeOf requires an object target."));
        }
        self.object_static("getPrototypeOf",args,host)
    }

    pub(super) fn reflect_prevent_extensions(&mut self,args:&[Value],host:&mut dyn Host)->Result<Value,Fault> {
        let target=args.first().unwrap_or(&Value::Undefined);
        match target {
            Value::Object(id)=>{
                if self.object(*id)?.proxy.is_some(){return self.proxy_prevent_extensions(*id,target,host).map(Value::Bool);}
                if self.object(*id)?.window_named_properties{return Ok(Value::Bool(false));}
            }
            Value::Function(_)=>{}
            Value::Host(handle)=>{
                self.validate_native_access(*handle,host)?;
                if host.unpreventable_extensions(*handle).map_err(Fault::new)?{return Ok(Value::Bool(false));}
                if !host.ordinary_integrity(*handle){return Err(Fault::new("Native host object integrity cannot be inspected or changed."));}
                self.ensure_native_expando(*handle,host,true)?;
                let id=*self.host_objects.get(handle).ok_or_else(||Fault::new("Native ordinary integrity backing is unavailable."))?;
                self.object_integrity("preventExtensions",&Value::Object(id))?;
                return Ok(Value::Bool(true));
            }
            _=>return Err(Fault::exception("TypeError","Reflect.preventExtensions requires an object target.")),
        }
        self.object_integrity("preventExtensions",target)?;
        Ok(Value::Bool(true))
    }

    // https://262.ecma-international.org/17.0/#sec-reflect.setprototypeof
    pub(super) fn reflect_set_prototype_of(&mut self,args:&[Value],host:&mut dyn Host)->Result<Value,Fault> {
        let target=args.first().unwrap_or(&Value::Undefined);
        if !matches!(target,Value::Object(_)|Value::Function(_)|Value::Host(_)) {
            return Err(Fault::exception("TypeError","Reflect.setPrototypeOf requires an object target."));
        }
        let prototype=self.prototype_argument(args.get(1).unwrap_or(&Value::Undefined))?;
        let result=if let Value::Host(handle)=target {
            self.set_native_wrapper_prototype_with_refusal(*handle,prototype,false,host)?
        } else {
            let object=Ordinary::from_value(target).expect("validated object target");
            let id=self.ordinary_id(object)?;
            if self.object(id)?.proxy.is_some() {self.proxy_set_prototype(id,prototype,host)?}
            else {self.set_prototype_with_refusal(object,prototype,false)?}
        };
        Ok(Value::Bool(result))
    }

    // https://262.ecma-international.org/17.0/#sec-reflect.getownpropertydescriptor
    pub(super) fn reflect_get_own_property_descriptor(&mut self,args:&[Value],host:&mut dyn Host)->Result<Value,Fault> {
        if !matches!(args.first(),Some(Value::Object(_)|Value::Function(_)|Value::Host(_))) {
            return Err(Fault::exception("TypeError","Reflect.getOwnPropertyDescriptor requires an object target."));
        }
        self.object_static("getOwnPropertyDescriptor",args,host)
    }

    pub(super) fn reflect_is_extensible(&mut self,args:&[Value],host:&mut dyn Host)->Result<Value,Fault> {
        if !matches!(args.first(),Some(Value::Object(_)|Value::Function(_)|Value::Host(_))) {
            return Err(Fault::exception("TypeError","Reflect.isExtensible requires an object target."));
        }
        self.object_static("isExtensible",args,host)
    }

    /// Original bounded own-key reflection; native targets keep the same
    /// owner/origin/lifetime gates as Object name and symbol inspection.
    pub(super) fn reflect_own_keys(&mut self,args:&[Value],host:&mut dyn Host)->Result<Value,Fault> {
        self.step()?;
        let target=args.first().unwrap_or(&Value::Undefined);
        if !matches!(target,Value::Object(_)|Value::Function(_)|Value::Host(_)) {
            return Err(Fault::exception("TypeError","Reflect.ownKeys requires an object target."));
        }
        if let Value::Object(proxy) = target {
            if self.object(*proxy)?.proxy.is_some() {
                return self.reflect_proxy_own_keys(*proxy, host);
            }
        }
        let names=self.inspection_own_string_keys(target,host)?;
        let symbols=if let Some(object)=self.symbol_backing(target,host)? {
            let id=self.ordinary_id(object)?;self.own_symbol_keys(id,false)?
        } else {Vec::new()};
        let count=names.len().checked_add(symbols.len()).filter(|count|*count<=self.limits.heap.object_properties)
            .ok_or_else(||Fault::new("Own-key reflection exceeds the property enumeration allowance."))?;
        let result=self.new_object(Some(count))?;
        // Snapshot names and Symbols before result construction. Create own
        // data properties directly so prototype setters cannot intercept them.
        for (index,key) in names.into_iter().map(StringKey::into_value).chain(symbols.into_iter().map(Value::Symbol)).enumerate() {
            self.step()?;self.set_property(result,index.to_string(),key)?;
        }
        Ok(Value::Object(result))
    }

    #[inline(never)]
    pub(super) fn reflect_get(
        &mut self,
        args: &[Value],
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let target = args.first().unwrap_or(&Value::Undefined);
        match target {
            Value::Object(id) => {
                self.object(*id)?;
            }
            Value::Function(id) => {
                self.ordinary_id(Ordinary::Function(*id))?;
            }
            Value::Host(handle) => self.validate_native_access(*handle, host)?,
            _ => {
                return Err(Fault::exception(
                    "TypeError",
                    "Reflect.get requires an object target.",
                ))
            }
        }
        let key = self.copy_value(args.get(1).unwrap_or(&Value::Undefined))?;
        let key = self.property_key(key, host)?;
        let receiver = args.get(2).unwrap_or(target);
        if let Value::Host(handle) = target {
            // Author key conversion can change a document's access state.
            self.validate_native_access(*handle, host)?;
            if !strict_equal(target, receiver) {
                if host.ordinary_integrity(*handle) {
                    self.reject_foreign_window(receiver,host)?;
                    let backing=self.symbol_backing(target,host)?
                        .ok_or_else(||Fault::new("Ordinary native property backing is unavailable."))?;
                    return match key {
                        PropertyKey::String(name)=>self.get_ordinary_property_with_receiver(backing,&name,receiver,host),
                        PropertyKey::StringUnits(units)=>self.get_units_property_with_receiver(backing,&units,receiver,host),
                        PropertyKey::Symbol(symbol)=>self.reflect_get_symbol(backing,symbol,receiver,host),
                    };
                }
                if host.named_units_prototype_first(*handle) {
                    if let PropertyKey::Symbol(key)=&key {
                        self.reject_foreign_window(receiver,host)?;
                        let backing=self.symbol_backing(target,host)?
                            .ok_or_else(||Fault::new("Native collection Symbol backing is unavailable."))?;
                        return self.reflect_get_symbol(backing,*key,receiver,host);
                    }
                    if let PropertyKey::String(name)=&key {
                        if super::property_index(name).is_none(){
                            self.reject_foreign_window(receiver,host)?;
                            if let Some(backing)=self.host_ordinary(*handle,name,host)?{
                                return self.get_ordinary_property_with_receiver(backing,name,receiver,host);
                            }
                            let value=self.collection_scalar_native(*handle,name,host)?;
                            return self.checked_value(value);
                        }
                        self.reject_foreign_window(receiver,host)?;
                        let value=self.host_get_checked(*handle,name,host)?;
                        if !matches!(value,Value::Undefined){return self.checked_value(value);}
                        let backing=self.symbol_backing(target,host)?
                            .ok_or_else(||Fault::new("Native collection backing is unavailable."))?;
                        return self.get_ordinary_property_with_receiver(backing,name,receiver,host);
                    }
                    if let PropertyKey::StringUnits(units)=&key {
                        self.reject_foreign_window(receiver,host)?;
                        self.property_name_units(units)?;
                        return self.read_native_named_units_with_receiver(*handle,units,receiver,host);
                    }
                }
                if host.named_units_setter(*handle) {
                    // Native named data retains its value regardless of the
                    // receiver. Inherited accessors use the actual receiver.
                    self.reject_foreign_window(receiver,host)?;
                    return match key {
                        PropertyKey::String(name)=>{
                            self.property_name(&name)?;
                            let present=host.named_scalar_presence(*handle,&name).map_err(Fault::new)?
                                .ok_or_else(||Fault::new("Native named presence is unavailable."))?;
                            if present {self.read_property(target,&name,host)} else {
                                let prototype=self.native_instance_prototype(*handle,host)?;
                                self.get_ordinary_property_with_receiver(prototype,&name,receiver,host)
                            }
                        }
                        PropertyKey::StringUnits(units)=>{
                            self.property_name_units(&units)?;
                            let present=host.named_units_presence(*handle,&units).map_err(Fault::new)?
                                .ok_or_else(||Fault::new("Native raw named presence is unavailable."))?;
                            if present {self.read_units_property(target,&units,host)} else {
                                let prototype=self.native_instance_prototype(*handle,host)?;
                                self.get_units_property_with_receiver(prototype,&units,receiver,host)
                            }
                        }
                        PropertyKey::Symbol(key)=>{
                            let backing=self.symbol_backing(target,host)?.ok_or_else(||Fault::new("Native Symbol backing is unavailable."))?;
                            self.reflect_get_symbol(backing,key,receiver,host)
                        }
                    };
                }
                // Opaque native slots do not yet expose descriptor/receiver
                // metadata. Never silently substitute target for receiver.
                return Err(Fault::new(
                    "Reflect.get with a different receiver on a native target is not implemented.",
                ));
            }
            return match key {
                PropertyKey::String(name) => self.read_property(target, &name, host),
                PropertyKey::StringUnits(name) => self.read_units_property(target, &name, host),
                PropertyKey::Symbol(key) => {
                    self.get_symbol_property(Value::Host(*handle), key, host)
                }
            };
        }
        let object = Ordinary::from_value(target).expect("validated ordinary target");
        // A borrowed builtin's realm never grants access to its actual native
        // receiver. Preserve the same callback gate as ordinary super reads.
        self.reject_foreign_window(receiver, host)?;
        match key {
            PropertyKey::String(name) => {
                self.get_ordinary_property_with_receiver(object, &name, receiver, host)
            }
            PropertyKey::StringUnits(name) => {
                self.get_units_property_with_receiver(object, &name, receiver, host)
            }
            PropertyKey::Symbol(key) => self.reflect_get_symbol(object, key, receiver, host),
        }
    }

    pub(super) fn reflect_get_symbol(
        &mut self,
        object: Ordinary,
        key: usize,
        receiver: &Value,
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let Some(owner) = self.symbol_dispatch_owner(object, key)? else {
            return Ok(Value::Undefined);
        };
        if self.objects[owner].proxy.is_some() {
            return self.proxy_get(owner, PropertyKey::Symbol(key), receiver, host);
        }
        self.materialize_native_symbol(owner,key)?;
        let property = &self.objects[owner].symbol_properties[&key];
        if let Some(accessor) = property.accessor {
            let receiver = if accessor.get.is_some() {
                self.copy_value(receiver)?
            } else {
                Value::Undefined
            };
            return self.call_accessor(accessor.get, receiver, &[], host);
        }
        if let Some(getter) = property.getter {
            let function = property.value.as_value()?.clone();
            let receiver = self.copy_value(receiver)?;
            return self.native_getter_in_realm(&function, getter, receiver);
        }
        let bytes = property.value.bytes();
        self.work(bytes)?;
        Ok(self.objects[owner].symbol_properties[&key]
            .value
            .as_value()?
            .clone())
    }

    // These families have virtual keys, aliasing or specialized definitions.
    // Their existing assignment routines can silently refuse in sloppy mode.
    pub(super) fn uses_stored_property_descriptors(&self, id: usize) -> bool {
        let object = &self.objects[id];
        object.length.is_none()
            && object.arguments.is_none()
            && object.regexp.is_none()
            && !matches!(
                &object.primitive,
                Some(primitive_wrappers::Data::String { .. })
            )
            && !matches!(&object.binary, Some(binary_data::Data::Typed(_)))
    }

    // OrdinarySetWithOwnDescriptor's data case. super already owns its value;
    // Reflect copies a borrowed argument only after the receiver accepts it.
    pub(super) fn set_stored_receiver_data(
        &mut self,
        id: usize,
        key: PropertyKey,
        take_value: impl FnOnce(&mut Self) -> Result<Value, Fault>,
    ) -> Result<bool, Fault> {
        match self.stored_descriptor_property(id, &key) {
            Some(property)
                if property.accessor.is_some()
                    || property.getter.is_some()
                    || !property.writable =>
            {
                return Ok(false);
            }
            None if !self.objects[id].extensible => return Ok(false),
            None if matches!(&key, PropertyKey::String(name) if self.rect_list_index(id, name).is_some()) => return Ok(false),
            _ => {}
        }
        let value = take_value(self)?;
        match key {
            PropertyKey::String(name) => self.store_property(id, name, value, None)?,
            PropertyKey::StringUnits(name) => self.store_units_property(id, name, value, None)?,
            PropertyKey::Symbol(key) => self.store_symbol_property(id, key, value, None)?,
        }
        Ok(true)
    }

    fn reflect_native_named_set(&mut self,handle:u32,key:PropertyKey,value:&Value,host:&mut dyn Host)->Result<bool,Fault>{
        self.validate_native_access(handle,host)?;
        let value=self.copy_value(value)?;
        match key {
            PropertyKey::String(name)=>self.host_write(handle,name,value,host)?,
            PropertyKey::StringUnits(units)=>self.assign_units_property(Value::Host(handle),units,value,host)?,
            PropertyKey::Symbol(_)=>return Err(Fault::new("Native symbol data receivers are not implemented.")),
        }
        Ok(true)
    }

    #[inline(never)]
    pub(super) fn reflect_set(
        &mut self,
        args: &[Value],
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let target = args.first().unwrap_or(&Value::Undefined);
        let base = Ordinary::from_value(target);
        if let Some(base) = base {
            self.ordinary_id(base)?;
        } else if let Value::Host(handle) = target {
            self.validate_native_access(*handle, host)?;
        } else {
            return Err(Fault::exception(
                "TypeError",
                "Reflect.set requires an object target.",
            ));
        }
        let key = self.copy_value(args.get(1).unwrap_or(&Value::Undefined))?;
        let key = self.property_key(key, host)?;
        let value = args.get(2).unwrap_or(&Value::Undefined);
        let receiver = args.get(3).unwrap_or(target);
        self.reject_foreign_window(receiver, host)?;
        let Some(base) = base else {
            self.reject_foreign_window(target, host)?;
            if let Value::Host(handle)=target {
                if host.ordinary_integrity(*handle) {
                    let backing=self.symbol_backing(target,host)?
                        .ok_or_else(||Fault::new("Ordinary native property backing is unavailable."))?;
                    return self.reflect_set_key(backing,key,value,receiver,host).map(Value::Bool);
                }
                if host.named_units_prototype_first(*handle) {
                    if let PropertyKey::String(name)=&key {
                        if super::property_index(name).is_some(){
                            let native=self.host_get_checked(*handle,name,host)?;
                            if !matches!(native,Value::Undefined){return Ok(Value::Bool(false));}
                            let backing=self.symbol_backing(target,host)?
                                .ok_or_else(||Fault::new("Native collection backing is unavailable."))?;
                            return self.reflect_set_key(backing,key,value,receiver,host).map(Value::Bool);
                        }
                    }
                }
                if matches!(key,PropertyKey::Symbol(_)) && host.symbol_property_owner(*handle).is_some() {
                    let backing=self.symbol_backing(target,host)?.ok_or_else(||Fault::new("Native Symbol backing is unavailable."))?;
                    return self.reflect_set_key(backing,key,value,receiver,host).map(Value::Bool);
                }
                if host.named_units_setter(*handle) {
                    // Web IDL's named setter wins only for the same receiver.
                    // Otherwise its ordinary own descriptor excludes named
                    // attributes, so continue at the genuine prototype chain.
                    if matches!(receiver,Value::Host(other) if other==handle)&&!matches!(key,PropertyKey::Symbol(_)) {
                        return self.reflect_native_named_set(*handle,key,value,host).map(Value::Bool);
                    }
                    let prototype=self.native_instance_prototype(*handle,host)?;
                    return self.reflect_set_key(prototype,key,value,receiver,host).map(Value::Bool);
                }
            }
            return Err(Fault::new(
                "Reflect.set on a native target is not implemented.",
            ));
        };
        Ok(Value::Bool(self.reflect_set_key(base, key, value, receiver, host)?))
    }

    #[inline(never)]
    pub(super) fn reflect_set_key(&mut self, mut current: Ordinary, key: PropertyKey, value: &Value,
                                 receiver: &Value, host: &mut dyn Host) -> Result<bool, Fault> {
        loop {
            self.step()?;
            let id = self.ordinary_id(current)?;
            if self.objects[id].proxy.is_some() {
                return self.proxy_set(id, key, value, receiver, host);
            }
            if !self.uses_stored_property_descriptors(id) {
                return Err(Fault::new(
                    "Reflect.set on this exotic prototype or target is not implemented.",
                ));
            }
            if let PropertyKey::String(name) = &key {
                self.materialize_host_accessor(id, name, true)?;
            }
            if let Some(property) = self.stored_descriptor_property(id, &key) {
                if let Some(accessor) = property.accessor {
                    let Some(setter) = accessor.set else {
                        return Ok(false);
                    };
                    let receiver = self.copy_value(receiver)?;
                    self.call_accessor(Some(setter), receiver, std::slice::from_ref(value), host)?;
                    return Ok(true);
                }
                if property.getter.is_some() || !property.writable {
                    return Ok(false);
                }
                break;
            }
            let Some(parent) = self.objects[id].prototype else {
                break;
            };
            current = parent;
        }
        if let Value::Host(handle)=receiver {
            self.validate_native_access(*handle,host)?;
            if host.ordinary_integrity(*handle) {
                if let PropertyKey::String(name)=&key {
                    if !host.native_descriptor_change_allowed(*handle,name) {
                        return Err(Fault::new("Native lifecycle property descriptors cannot be changed by this subset."));
                    }
                }
                let backing=self.symbol_backing(receiver,host)?
                    .ok_or_else(||Fault::new("Ordinary native property backing is unavailable."))?;
                let id=self.ordinary_id(backing)?;
                return self.set_stored_receiver_data(id,key,|runtime|runtime.copy_value(value));
            }
            if host.named_units_prototype_first(*handle)
                && matches!(&key,PropertyKey::String(name) if super::property_index(name).is_some()) {
                self.ensure_native_expando(*handle,host,false)?;
                return Ok(false);
            }
            if host.named_units_setter(*handle)&&!matches!(key,PropertyKey::Symbol(_)) {
                return self.reflect_native_named_set(*handle,key,value,host);
            }
            if matches!(key,PropertyKey::Symbol(_)) && host.symbol_property_owner(*handle).is_some() {
                let backing=self.symbol_backing(receiver,host)?.ok_or_else(||Fault::new("Native Symbol backing is unavailable."))?;
                let id=self.ordinary_id(backing)?;
                return self.set_stored_receiver_data(id,key,|runtime|runtime.copy_value(value));
            }
            return Err(Fault::new(
                "Reflect.set cannot define data on a native receiver.",
            ));
        }
        let Some(receiver) = Ordinary::from_value(receiver) else {
            return Ok(false);
        };
        let id = self.ordinary_id(receiver)?;
        if self.objects[id].proxy.is_some() {
            return self.proxy_receiver_set_data(id, key, value, host);
        }
        if !self.uses_stored_property_descriptors(id) {
            return Err(Fault::new(
                "Reflect.set on this exotic data receiver is not implemented.",
            ));
        }
        self.set_stored_receiver_data(
            id,
            key,
            |runtime| runtime.copy_value(value),
        )
    }
}

#[cfg(test)]
#[path = "reflect_own_keys_tests.rs"]
mod own_keys_tests;

#[cfg(test)]
mod dataset_reflect_get_security_tests {
    use super::*;
    struct NativeNamed { window:super::tests::WindowReceiverHost, probes:usize, gets:usize }
    impl Host for NativeNamed {
        fn native_access_owner(&self,handle:u32)->Option<u32>{
            if handle==42 {Some(77)} else {self.window.native_access_owner(handle)}
        }
        fn window_context(&self,handle:u32)->Option<WindowContext>{self.window.window_context(handle)}
        fn validate_window_access(&self,caller:Option<u32>,window:u32)->Result<(),String>{self.window.validate_window_access(caller,window)}
        fn named_units_setter(&self,handle:u32)->bool{handle==42}
        fn named_scalar_presence(&mut self,handle:u32,_:&str)->Result<Option<bool>,String>{assert_eq!(handle,42);self.probes+=1;Ok(Some(true))}
        fn named_units_presence(&mut self,handle:u32,_:&[u16])->Result<Option<bool>,String>{assert_eq!(handle,42);self.probes+=1;Ok(Some(true))}
        fn get(&mut self,handle:u32,name:&str)->Result<Value,String>{assert_eq!((handle,name),(42,"value"));self.gets+=1;Ok(Value::Number(37.0))}
        fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
        fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
    }
    #[test]
    fn dataset_reflect_get_foreign_receiver_guards_precede_named_data_and_symbol_store(){
        let mut r=Runtime::for_test();r.bind_browser_global(77).unwrap();
        let mut h=NativeNamed{window:super::tests::WindowReceiverHost{same_origin:true},probes:0,gets:0};
        let symbol=r.execute("Symbol('receiver')",&mut h).unwrap();
        for same_origin in [true,false]{h.window.same_origin=same_origin;
            for key in [Value::String("value".into()),Value::StringUnits(vec![120,0xd800]),symbol.clone()]{
                let stores=r.native_symbol_backings.len();r.begin_job();
                let error=r.reflect_get(&[Value::Host(42),key,Value::Host(88)],&mut h).unwrap_err();
                assert!(error.message.contains(if same_origin{"foreign Window operation is not implemented"}else{"same-origin"}),"{}",error.message);
                assert_eq!((h.probes,h.gets),(0,0));assert_eq!(r.native_symbol_backings.len(),stores);assert!(r.transient_registration_is_empty());
            }
        }
        r.begin_job();assert_eq!(r.reflect_get(&[Value::Host(42),Value::String("value".into()),Value::Number(3.0)],&mut h).unwrap().to_number(),37.0);assert_eq!((h.probes,h.gets),(1,1));
    }
}
