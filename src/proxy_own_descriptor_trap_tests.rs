//! Original callable Proxy own-descriptor and shared-consumer witnesses.
use super::{Host, Runtime, Value};

struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected native read") }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected native write") }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected native call") }
}
fn check(source: &str) {
    let mut runtime = Runtime::for_test();
    runtime.execute(source, &mut NoHost).unwrap();
    assert!(runtime.transient_registration_is_empty());
}

#[test]
fn proxy_own_descriptor_trap_completed_fresh_descriptor_receiver_and_exact_keys() { check(r#"
    var target={}, result={value:9,configurable:true}, handler={getOwnPropertyDescriptor:function(t,k){
        if(this!==handler||t!==target||arguments.length!==2)throw 'receiver';seen=k;return result;
    }}, proxy=new Proxy(target,handler),seen;
    var d=Object.getOwnPropertyDescriptor(proxy,'virtual');
    if(d===result||d.value!==9||d.writable||d.enumerable||!d.configurable||Object.getPrototypeOf(d)!==Object.prototype||seen!=='virtual')throw 'completed fresh descriptor';
    d.value=12;if(result.value!==9||Object.hasOwn(target,'virtual')||Object.hasOwn(d,'get'))throw 'alias or target mutation';
    var symbol=Symbol('key'), raw='\ud800';
    if(!Object.hasOwn(proxy,symbol)||seen!==symbol||!Object.prototype.hasOwnProperty.call(proxy,raw)||seen!==raw||Object.prototype.propertyIsEnumerable.call(proxy,raw))throw 'exact keys and predicates';
    result=function(){};result.value=4;result.configurable=true;
    if(Object.getOwnPropertyDescriptor(proxy,'fn').value!==4)throw 'function descriptor object';
"#); }

#[test]
fn proxy_own_descriptor_trap_absence_invariants_and_invalid_result_types() { check(r#"
    var target={x:1},answer,handler={getOwnPropertyDescriptor:function(){return answer;}},proxy=new Proxy(target,handler),bad=0;
    if(Object.hasOwn(proxy,'x')||Object.getOwnPropertyDescriptor(proxy,'x')!==undefined||target.x!==1)throw 'configurable absence';
    Object.preventExtensions(target);
    try{Object.hasOwn(proxy,'x');}catch(e){if(e.name!=='TypeError')throw e;bad++;}
    if(Object.hasOwn(proxy,'absent'))throw 'absent nonextensible';
    target={};Object.defineProperty(target,'x',{value:1});proxy=new Proxy(target,handler);
    try{Object.getOwnPropertyDescriptor(proxy,'x');}catch(e){if(e.name!=='TypeError')throw e;bad++;}
    for(var value of [null,1,true,'x',Symbol('bad')]){answer=value;try{Object.hasOwn(proxy,'x');}catch(e){if(e.name!=='TypeError')throw e;bad++;}}
    if(bad!==7)throw 'absence or type invariants';
    var marker={},caught=false;handler.getOwnPropertyDescriptor=function(){throw marker;};
    try{Object.hasOwn(proxy,'x');}catch(e){caught=e===marker;}if(!caught)throw 'abrupt identity';
"#); }

#[test]
fn proxy_own_descriptor_trap_target_snapshot_precedes_result_conversion() { check(r#"
    var target={},order='',descriptor={configurable:true},handler={getOwnPropertyDescriptor:function(){order+='t';return descriptor;}},proxy=new Proxy(target,handler);
    Object.defineProperty(descriptor,'enumerable',{get:function(){order+='e';Object.preventExtensions(target);return true;}});
    if(!Object.getOwnPropertyDescriptor(proxy,'x').enumerable||order!=='te'||Object.isExtensible(target))throw 'extensibility snapshot';
    target={x:7};proxy=new Proxy(target,handler);descriptor={value:9,writable:true,configurable:true};
    Object.defineProperty(descriptor,'enumerable',{get:function(){Object.defineProperty(target,'x',{configurable:false,writable:false});return false;}});
    if(Object.getOwnPropertyDescriptor(proxy,'x').value!==9||Object.getOwnPropertyDescriptor(target,'x').writable)throw 'configurable snapshot';
    target={};proxy=new Proxy(target,handler);Object.defineProperty(target,'x',{value:7,writable:true});descriptor={value:9,writable:true};
    Object.defineProperty(descriptor,'enumerable',{get:function(){Object.defineProperty(target,'x',{writable:false});return false;}});
    if(Object.getOwnPropertyDescriptor(proxy,'x').value!==9||target.x!==7)throw 'writable snapshot';
"#); }

#[test]
fn proxy_own_descriptor_trap_data_shapes_same_value_and_forbidden_transitions() { check(r#"
    var target={},answer,handler={getOwnPropertyDescriptor:function(){return answer;}},proxy=new Proxy(target,handler),count=0;
    function bad(d){answer=d;try{Object.getOwnPropertyDescriptor(proxy,'x');}catch(e){if(e.name!=='TypeError')throw e;count++;return;}throw 'accepted invalid descriptor';}
    bad({value:1});bad({get:function(){},value:1,configurable:true});bad({get:1,configurable:true});
    Object.preventExtensions(target);bad({value:1,configurable:true});
    target={};proxy=new Proxy(target,handler);Object.defineProperty(target,'x',{value:NaN,enumerable:true});
    answer={value:NaN,enumerable:true};if(!Number.isNaN(Object.getOwnPropertyDescriptor(proxy,'x').value))throw 'NaN SameValue';
    bad({value:0,enumerable:true});bad({value:NaN,writable:true,enumerable:true});bad({value:NaN,enumerable:false});bad({value:NaN,enumerable:true,configurable:true});bad({get:function(){},enumerable:true});
    target={};proxy=new Proxy(target,handler);Object.defineProperty(target,'x',{value:0});bad({value:-0});
    target={};proxy=new Proxy(target,handler);Object.defineProperty(target,'x',{value:1,writable:true});bad({value:1,writable:false});
    answer={value:2,writable:true};if(Object.getOwnPropertyDescriptor(proxy,'x').value!==2||target.x!==1||count!==11)throw 'writable invariant';
"#); }

#[test]
fn proxy_own_descriptor_trap_accessor_identity_field_order_and_partial_effects() { check(r#"
    var calls=0,get=function(){calls++;return 1;},set=function(){calls++;},target={},answer,handler={getOwnPropertyDescriptor:function(){return answer;}},proxy=new Proxy(target,handler);
    Object.defineProperty(target,'x',{get:get,set:set,enumerable:true});answer={get:get,set:set,enumerable:true};
    var d=Object.getOwnPropertyDescriptor(proxy,'x');if(d.get!==get||d.set!==set||calls||Object.hasOwn(d,'value')||d.configurable)throw 'accessor identity';
    answer={get:get,enumerable:true};var bad=false;try{Object.hasOwn(proxy,'x');}catch(e){bad=e.name==='TypeError';}if(!bad||calls)throw 'missing setter identity';
    target={};proxy=new Proxy(target,handler);var order='',marker={},fields={},holder={};answer=Object.create(holder);
    for(var name of ['enumerable','configurable','value','writable','get','set']){(function(key){Object.defineProperty(holder,key,{get:function(){order+=key+';';if(key==='value'){fields.effect=1;throw marker;}return true;}});})(name);}
    var caught=false;try{Object.getOwnPropertyDescriptor(proxy,'new');}catch(e){caught=e===marker;}
    if(!caught||order!=='enumerable;configurable;value;'||fields.effect!==1)throw 'conversion order and partial effects';
"#); }

#[test]
fn proxy_own_descriptor_trap_enumeration_for_in_and_receiver_definition_consumers() { check(r#"
    var proto={hidden:5},target=Object.create(proto);target.actual=2;
    var proxy=new Proxy(target,{ownKeys:function(){return ['virtual','actual','hidden'];},getOwnPropertyDescriptor:function(t,k){if(k==='hidden')return undefined;return {value:0,writable:true,enumerable:true,configurable:true};},get:function(t,k){return k==='virtual'?7:t[k];}});
    if(Object.keys(proxy).join(',')!=='virtual,actual'||Object.values(proxy).join(',')!=='7,2')throw 'enumeration filtering';
    var d=Object.getOwnPropertyDescriptors(proxy);if(d.virtual.value!==0||d.actual.value!==0||Object.hasOwn(d,'hidden'))throw 'descriptor collection';
    var names='';for(var key in proxy){names+=key+',';}if(names!=='virtual,actual,hidden,')throw 'for-in absent prototype shadow';
    var raw={},answer={value:1,writable:false,configurable:true},seen,receiver=new Proxy(raw,{getOwnPropertyDescriptor:function(){return answer;},defineProperty:function(t,k,d){seen=d;return true;}}),source={x:1};
    if(Reflect.set(source,'x',2,receiver)!==false||seen!==undefined)throw 'readonly receiver';
    answer.writable=true;if(!Reflect.set(source,'x',3,receiver)||seen.value!==3||Object.hasOwn(seen,'writable'))throw 'existing receiver descriptor';
    answer=undefined;if(!Reflect.set(source,'x',4,receiver)||seen.value!==4||!seen.writable||!seen.enumerable||!seen.configurable)throw 'absent receiver descriptor';
"#); }

#[test]
fn proxy_own_descriptor_trap_actual_intrinsic_realm_and_restoration() {
    let mut runtime=Runtime::for_capacity_test();
    let realm=runtime.allocate_intrinsic_realm().unwrap();
    let object=runtime.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,"Object")).unwrap();
    runtime.define_global("ChildObject",object).unwrap();
    runtime.execute("var p=new Proxy({},{getOwnPropertyDescriptor:function(){return {value:7,configurable:true};}}),d=ChildObject.getOwnPropertyDescriptor(p,'x');if(Object.getPrototypeOf(d)!==ChildObject.prototype||d.value!==7||Object.getPrototypeOf({})!==Object.prototype)throw 'descriptor result realm';",&mut NoHost).unwrap();
    assert_eq!(runtime.active_realm,None);assert_eq!(runtime.global_environment,0);assert!(runtime.transient_registration_is_empty());
}

#[test]
fn proxy_own_descriptor_trap_fatal_queue_cancellation_and_fresh_job_recovery() {
    let mut runtime=Runtime::for_test();
    runtime.execute("var effects=0,tail=0,caught=0,finalized=0,p=new Proxy({},{getOwnPropertyDescriptor:function(){effects++;while(true){}}});Promise.resolve().then(function(){try{Object.hasOwn(p,'x');}catch(e){caught++;}finally{finalized++;}});Promise.resolve().then(function(){tail++;});",&mut NoHost).unwrap();
    let steps=runtime.limits.steps;runtime.limits.steps=2048;runtime.begin_job();
    let error=runtime.microtask_checkpoint(&mut NoHost).unwrap_err();assert!(error.contains("Execution step limit reached (2048 per job)"),"{error}");assert!(runtime.transient_registration_is_empty());
    runtime.limits.steps=steps;runtime.begin_job();runtime.execute("if(effects!==1||tail||caught||finalized)throw 'fatal effects';var q=new Proxy({},{getOwnPropertyDescriptor:function(){return {configurable:true};}});if(!Object.hasOwn(q,'x'))throw 'fresh operation';Promise.resolve().then(function(){tail++;});",&mut NoHost).unwrap();
    assert!(runtime.microtask_checkpoint(&mut NoHost).unwrap().is_empty());runtime.begin_job();runtime.execute("if(tail!==1)throw 'fresh queue';",&mut NoHost).unwrap();assert!(runtime.transient_registration_is_empty());
}

#[test]
fn proxy_own_descriptor_trap_revocation_live_lookup_and_later_recovery() { check(r#"
    var handler={},revoked=Proxy.revocable({},handler),proxy=revoked.proxy,calls=0;
    Object.defineProperty(handler,'getOwnPropertyDescriptor',{get:function(){revoked.revoke();return function(){calls++;return {value:3,configurable:true};};}});
    if(Object.getOwnPropertyDescriptor(proxy,'x').value!==3||calls!==1)throw 'captured target after revoke';
    var caught=false;try{Object.hasOwn(proxy,'x');}catch(e){caught=e.name==='TypeError';}if(!caught||calls!==1)throw 'subsequent revoked operation';
    handler={getOwnPropertyDescriptor:2};proxy=new Proxy({},handler);caught=false;
    try{Object.hasOwn(proxy,'x');}catch(e){caught=e.name==='TypeError';}if(!caught)throw 'noncallable method';
    handler.getOwnPropertyDescriptor=null;if(Object.hasOwn(proxy,'x'))throw 'nullish recovery';
"#); }

#[test]
fn proxy_own_descriptor_trap_small_stack_guards_unwind_and_recovery() {
    std::thread::Builder::new().stack_size(1024*1024).spawn(|| {
        let mut runtime=Runtime::for_test();
        runtime.execute("var calls=0,answer={value:7,configurable:true},p=new Proxy({},{getOwnPropertyDescriptor:function(){calls++;return answer;}});",&mut NoHost).unwrap();
        let proxy=runtime.binding_value(runtime.global_environment,"p").unwrap();
        let heap=runtime.limits.heap;
        runtime.limits.heap.objects=runtime.objects.len();runtime.begin_job();
        let present=runtime.object_static("hasOwn",&[proxy.clone(),Value::String("x".into())],&mut NoHost).unwrap();
        assert!(matches!(present,Value::Bool(true)));assert!(runtime.transient_registration_is_empty());
        let enumerable=runtime.object_method("propertyIsEnumerable",proxy.clone(),&[Value::String("x".into())],&mut NoHost).unwrap();
        assert!(matches!(enumerable,Value::Bool(false)));assert!(runtime.transient_registration_is_empty());
        let error=runtime.object_static("getOwnPropertyDescriptor",&[proxy,Value::String("x".into())],&mut NoHost).unwrap_err();
        assert!(error.exception.is_none()&&error.message.contains("Object identity limit"),"{}",error.message);
        assert_eq!(runtime.transient_roots.owned_call_depth,0);assert!(runtime.transient_registration_is_empty());
        runtime.limits.heap=heap;runtime.begin_job();
        runtime.execute("if(calls!==3)throw 'preserved trap effect';if(Object.getOwnPropertyDescriptor(p,'x').value!==7||calls!==4)throw 'descriptor allocation recovery';",&mut NoHost).unwrap();
        assert!(runtime.transient_registration_is_empty());
    }).unwrap().join().unwrap();
}
