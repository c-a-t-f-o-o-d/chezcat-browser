//! Original callable Proxy definition trap identity and invariant witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _:u32, _:&str)->Result<Value,String>{panic!("unexpected native read")}
    fn set(&mut self, _:u32, _:&str, _:Value)->Result<(),String>{panic!("unexpected native write")}
    fn call(&mut self, _:u32, _:&str, _:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}

#[test]
fn proxy_define_trap_conversion_order_exact_keys_and_accessor_fields() { check(r#"
var log='',raw=String.fromCharCode(0xD800),symbol=Symbol('exact'),value={},getter=function(){throw 'not called';},setter=function(){throw 'not called';},seen=[],target={},handler=Object.create({get defineProperty(){log+='t';return function(t,k,d){log+='T';if(this!==handler||t!==target)throw 'receiver';seen.push([k,d]);return true;};}}),p=new Proxy(target,handler),key={toString:function(){log+='k';return raw;}},d={get enumerable(){log+='e';return true;},get configurable(){log+='c';return true;},get get(){log+='g';return getter;},get set(){log+='s';return setter;}};
Object.defineProperty(p,key,d);if(log!=='kecgstT'||seen[0][0]!==raw||seen[0][1].get!==getter||seen[0][1].set!==setter||Object.keys(seen[0][1]).join(',')!=='get,set,enumerable,configurable')throw 'conversion order';
Object.defineProperty(p,symbol,{value:value,configurable:true});if(seen[1][0]!==symbol||seen[1][1].value!==value||Object.hasOwn(seen[1][1],'writable')||Reflect.ownKeys(target).length)throw 'exact Symbol sparse';
"#); }

#[test]
fn proxy_define_trap_post_callback_nonextensible_and_configurable_invariants() { check(r#"
function rejected(p,k,d){var caught;try{Reflect.defineProperty(p,k,d);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'missing invariant TypeError';}
var target={},handler={defineProperty:function(){return true;}},p=new Proxy(target,handler);
rejected(p,'new',{value:1,configurable:false});if(Object.hasOwn(target,'new'))throw 'invented fixed property';
Object.defineProperty(target,'x',{value:1,writable:true,configurable:true});rejected(p,'x',{configurable:false});
handler.defineProperty=function(t,k,d){Object.defineProperty(t,k,d);return true;};if(!Reflect.defineProperty(p,'x',{configurable:false})||Object.getOwnPropertyDescriptor(target,'x').configurable)throw 'actual fixed mutation';
handler.defineProperty=function(t,k,d){Object.preventExtensions(t);return true;};rejected(p,'new',{value:2});if(Object.isExtensible(target)||Object.hasOwn(target,'new'))throw 'live extensibility';
handler.defineProperty=function(){return false;};if(Reflect.defineProperty(p,'new',{configurable:false})!==false)throw 'false skips invariants';
handler.defineProperty=function(t,k,d){delete t.x;return true;};if(!Reflect.defineProperty(p,'x',{}))throw 'existing fixed generic';
"#); }

#[test]
fn proxy_define_trap_fixed_data_same_value_and_writable_transition() { check(r#"
function rejects(p,k,d){var caught;try{Object.defineProperty(p,k,d);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'fixed data invariant';}
var target={},p=new Proxy(target,{defineProperty:function(){return true;}});Object.defineProperty(target,'n',{value:NaN});Object.defineProperty(target,'z',{value:0});Object.defineProperty(target,'w',{value:1,writable:true});
if(!Reflect.defineProperty(p,'n',{value:NaN})||!Reflect.defineProperty(p,'z',{value:0}))throw 'SameValue';rejects(p,'z',{value:-0});rejects(p,'n',{value:1});rejects(p,'n',{writable:true});rejects(p,'w',{writable:false});rejects(p,'n',{get:function(){}});rejects(p,'n',{enumerable:true});rejects(p,'n',{configurable:true});
var h={defineProperty:function(t,k,d){Object.defineProperty(t,k,d);return true;}},q=new Proxy(target,h);if(!Reflect.defineProperty(q,'w',{value:7,writable:false})||target.w!==7||Object.getOwnPropertyDescriptor(target,'w').writable)throw 'actual freeze';
"#); }

#[test]
fn proxy_define_trap_accessor_identity_no_getter_and_descriptor_pollution() { check(r#"
var calls=0,getter=function(){calls++;throw 'value getter';},setter=function(){calls++;throw 'value setter';},target={},p=new Proxy(target,{defineProperty:function(){return true;}});Object.defineProperty(target,'x',{get:getter,set:setter});
if(!Reflect.defineProperty(p,'x',{get:getter,set:setter})||!Reflect.defineProperty(p,'x',{}))throw 'same accessors';
var caught;try{Reflect.defineProperty(p,'x',{get:undefined});}catch(e){caught=e;}if(!(caught instanceof TypeError)||calls)throw 'changed getter';caught=undefined;try{Reflect.defineProperty(p,'x',{value:1});}catch(e){caught=e;}if(!(caught instanceof TypeError)||calls)throw 'accessor kind';
var seen,h={defineProperty:function(t,k,d){seen=d;return true;}},q=new Proxy({},h),descriptor=Object.create(null);descriptor.value=7;descriptor.configurable=true;Object.defineProperty(Object.prototype,'value',{set:function(){throw 'inherited descriptor setter';},configurable:true});Object.defineProperty(q,'y',descriptor);delete Object.prototype.value;if(seen.value!==7||!Object.hasOwn(seen,'value')||calls)throw 'own descriptor construction';
"#); }

#[test]
fn proxy_define_trap_abrupt_identity_reentry_revocation_and_partial_effects() { check(r#"
var marker={},target={},calls=0,pair=Proxy.revocable(target,{defineProperty:function(t,k,d){calls++;t.effect=marker;pair.revoke();throw marker;}}),caught;try{Object.defineProperty(pair.proxy,'x',{value:1});}catch(e){caught=e;}if(caught!==marker||target.effect!==marker||calls!==1||Object.hasOwn(target,'x'))throw 'abrupt identity';caught=undefined;try{Reflect.defineProperty(pair.proxy,'x',{});}catch(e){caught=e;}if(!(caught instanceof TypeError)||calls!==1)throw 'revoked later';
var depth=0,order='',h={defineProperty:function(t,k,d){order+=k;if(!depth){depth++;Object.defineProperty(q,'inner',{value:2});depth--;}Object.defineProperty(t,k,d);return true;}},other={},q=new Proxy(other,h);Object.defineProperty(q,'outer',{value:1});if(order!=='outerinner'||other.outer!==1||other.inner!==2)throw 'reentry';
var t={},n=0,r=new Proxy(t,{defineProperty:function(t,k,d){if(n++)throw marker;Object.defineProperty(t,k,d);return true;}});caught=undefined;try{Object.defineProperties(r,{a:{value:7},b:{value:9}});}catch(e){caught=e;}if(caught!==marker||t.a!==7||Object.hasOwn(t,'b'))throw 'ordered partial definitions';
"#); }

#[test]
fn proxy_define_trap_set_receiver_json_false_and_species_definition_paths() { check(r#"
var target={},seen=[],handler={defineProperty:function(t,k,d){seen.push(d);return Reflect.defineProperty(t,k,d);}},p=new Proxy(target,handler);if(!Reflect.set(p,'x',7)||!Reflect.set(p,'x',9)||target.x!==9||seen.length!==2||seen[0].writable!==true||seen[0].enumerable!==true||seen[0].configurable!==true||Object.keys(seen[1]).join(',')!=='value')throw 'Set descriptor shape';
var defs=0,t={a:1},q=new Proxy(t,{defineProperty:function(t,k,d){defs++;if(k!=='a'||d.value!==8||!d.enumerable||!d.writable||!d.configurable)throw 'JSON descriptor';return false;}}),out=JSON.parse('{"first":0,"branch":null}',function(k,v){if(k==='first')this.branch=q;if(this===q)return 8;return v;});if(out.branch!==q||t.a!==1||defs!==1)throw 'JSON ignored false';
var source=['A','B'],holder={},resultTarget={},result=new Proxy(resultTarget,{defineProperty:function(t,k,d){if(!d.enumerable||!d.writable||!d.configurable)throw 'species flags';return Reflect.defineProperty(t,k,d);}});holder[Symbol.species]=function(){return result;};source.constructor=holder;if(source.map(function(v){return v+'!';})!==result||resultTarget[0]!=='A!'||resultTarget[1]!=='B!'||Object.hasOwn(resultTarget,'length'))throw 'species definitions';
"#); }

#[test]
fn proxy_define_trap_actual_intrinsic_realm_descriptor_and_restoration() {
    let mut r=Runtime::for_capacity_test();
    let realm=r.allocate_intrinsic_realm().unwrap();
    let object=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,"Object")).unwrap();
    r.define_global("ChildObject",object).unwrap();
    r.execute("var seen,handler={defineProperty:function(t,k,d){seen=d;return true;}},p=new Proxy({},handler);ChildObject.defineProperty(p,'x',{value:7});if(Object.getPrototypeOf(seen)!==ChildObject.prototype||seen.value!==7||Object.getPrototypeOf({})!==Object.prototype)throw 'descriptor creation realm';",&mut NoHost).unwrap();
    assert_eq!(r.active_realm,None);assert_eq!(r.global_environment,0);assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_define_trap_fatal_queue_cancellation_and_fresh_job_recovery() {
    let mut r=Runtime::for_test();r.execute("var effects=0,tail=0,caught=0,finalized=0,p=new Proxy({},{defineProperty:function(){effects++;while(true){}}});Promise.resolve().then(function(){try{Object.defineProperty(p,'x',{value:1});}catch(e){caught++;}finally{finalized++;}});Promise.resolve().then(function(){tail++;});",&mut NoHost).unwrap();
    let steps=r.limits.steps;r.limits.steps=2048;r.begin_job();let error=r.microtask_checkpoint(&mut NoHost).unwrap_err();assert!(error.contains("Execution step limit reached (2048 per job)"),"{error}");assert!(r.transient_registration_is_empty());
    r.limits.steps=steps;r.begin_job();r.execute("if(effects!==1||tail||caught||finalized)throw 'fatal effects';var target={},q=new Proxy(target,{defineProperty:function(t,k,d){return Reflect.defineProperty(t,k,d);}});Object.defineProperty(q,'x',{value:17});if(target.x!==17)throw 'fresh operation';Promise.resolve().then(function(){tail++;});",&mut NoHost).unwrap();assert!(r.microtask_checkpoint(&mut NoHost).unwrap().is_empty());r.begin_job();r.execute("if(tail!==1)throw 'fresh queue';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
fn check(source:&str){let mut runtime=Runtime::for_test();runtime.execute(source,&mut NoHost).unwrap();assert!(runtime.transient_registration_is_empty());}

#[test]
fn proxy_define_trap_exact_receiver_sparse_descriptor_and_boolean_result() {
    check(r#"
var target={},seen,handler={defineProperty:function(t,k,d){if(this!==handler||t!==target||k!=='x'||arguments.length!==3)throw 'trap receiver';seen=d;return {}; }},proxy=new Proxy(target,handler),value={};
if(Object.defineProperty(proxy,'x',{value:value,writable:true})!==proxy||seen.value!==value||seen.writable!==true||Object.hasOwn(seen,'enumerable')||Object.hasOwn(seen,'configurable')||Object.hasOwn(target,'x'))throw 'descriptor fields or trap result';
if(Object.getPrototypeOf(seen)!==Object.prototype||Object.getOwnPropertyDescriptor(seen,'value').writable!==true)throw 'ordinary descriptor';
handler.defineProperty=function(){return 0;};if(Reflect.defineProperty(proxy,'y',{value:1})!==false)throw 'Reflect false';var caught;try{Object.defineProperty(proxy,'y',{value:1});}catch(e){caught=e;}if(!(caught instanceof TypeError)||Object.hasOwn(target,'y'))throw 'Object false';
"#);
}

#[test]
fn proxy_define_trap_descriptor_allocation_guards_and_small_stack_recovery() {
    std::thread::Builder::new().stack_size(1024*1024).spawn(|| {
        for mode in ["objects","properties","depth"] {
            let mut r=Runtime::for_test();
            let proxy=r.execute("var target={},calls=0,p=new Proxy(target,{defineProperty:function(t,k,d){calls++;return Reflect.defineProperty(t,k,d);}});p;",&mut NoHost).unwrap();
            let descriptor=r.execute("({value:7});",&mut NoHost).unwrap();
            let heap=r.limits.heap;r.begin_job();
            match mode {"objects"=>r.limits.heap.objects=r.objects.len(),"properties"=>r.limits.heap.properties=r.properties,_=>r.call_depth=MAX_CALL_DEPTH}
            let error=r.object_static("defineProperty",&[proxy,Value::String("x".into()),descriptor],&mut NoHost).unwrap_err();
            assert!(error.exception.is_none(),"{mode}: {}",error.message);assert_eq!(r.transient_roots.owned_call_depth,0);assert!(r.transient_registration_is_empty());
            r.limits.heap=heap;r.call_depth=0;r.begin_job();r.execute("if(calls||Object.hasOwn(target,'x'))throw 'allocation effects';Object.defineProperty(p,'x',{value:7});if(calls!==1||target.x!==7)throw 'allocation recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
        }
    }).unwrap().join().unwrap();
}

#[test]
fn proxy_define_trap_fixed_deferred_descriptors_do_not_allocate_unused_identities() {
    let mut r=Runtime::for_test();let target=r.new_object(None).unwrap();
    r.define_host_attribute(target,77,"field","read",Some("write")).unwrap();
    r.define_host_attribute(target,77,"readonly","read",None).unwrap();
    r.deferred_native_method(target,"method",Builtin::ReflectGet).unwrap();
    r.deferred_native_method(target,"ready",Builtin::ReflectGet).unwrap();
    let StoredValue::DeferredNative(index)=r.objects[target].properties["ready"].value else {panic!("pending method")};
    r.materialize_native_property(target,"ready").unwrap();
    r.store_property(target,"alias".into(),Value::Undefined,Some((true,false,false))).unwrap();
    r.objects[target].properties.get_mut("alias").unwrap().value=StoredValue::DeferredNative(index);
    r.define_host_attribute(target,77,"realized","read",Some("write")).unwrap();r.materialize_host_accessor(target,"realized",false).unwrap();
    let getter=r.objects[target].properties["realized"].accessor.unwrap().get.unwrap();r.define_global("realizedGetter",Value::Function(getter)).unwrap();

    for name in ["field","readonly","method","ready","realized"] {let property=r.objects[target].properties.get_mut(name).unwrap();property.configurable=false;property.writable=false;}
    r.define_global("fixedTarget",Value::Object(target)).unwrap();
    r.execute("var handler={defineProperty:function(){return true;}},p=new Proxy(fixedTarget,handler),empty={},data={value:7},unset={get:undefined},unsetSetter={set:undefined},flags={configurable:true},wrongEnum={enumerable:false},kind={get:handler.defineProperty},setterKind={set:handler.defineProperty},functionValue={value:handler.defineProperty},aliasDescriptor={value:fixedTarget.ready},realizedDescriptor={get:realizedGetter};Reflect.defineProperty({},'warm',{});",&mut NoHost).unwrap();
    let proxy=r.binding_value(r.global_environment,"p").unwrap();
    let cases=[("field","empty",true),("field","flags",false),("field","wrongEnum",false),("field","data",false),("field","unset",false),("field","unsetSetter",false),("readonly","unsetSetter",true),("method","empty",true),("method","data",false),("method","kind",false),("field","kind",false),("field","setterKind",false),("method","functionValue",false),("alias","aliasDescriptor",true),("realized","realizedDescriptor",true)];
    let inputs=cases.iter().map(|(_,name,_)|r.binding_value(r.global_environment,name).unwrap()).collect::<Vec<_>>();
    let count=r.function_arena.occupied;let limit=r.limits.capacity.functions;r.limits.capacity.functions=count;
    for ((name,_,success),descriptor) in cases.into_iter().zip(inputs) {
        r.begin_job();let result=r.reflect_define_property(&[proxy.clone(),Value::String(name.into()),descriptor],&mut NoHost);
        if success {assert!(matches!(result,Ok(Value::Bool(true))),"{name}");}else{let error=result.unwrap_err();assert!(error.exception.is_some()&&error.message.contains("violates the target descriptor"),"{}",error.message);}
        assert_eq!(r.function_arena.occupied,count);assert!(r.transient_registration_is_empty());
    }
    assert!(matches!(r.objects[target].properties["method"].value,StoredValue::DeferredNative(_)));
    assert!(matches!(r.objects[target].properties["alias"].value,StoredValue::DeferredNative(_)));assert_eq!(r.objects[target].properties["realized"].accessor.unwrap().set,None);
    assert_eq!(r.objects[target].properties["field"].accessor.unwrap().get,None);assert_eq!(r.objects[target].properties["field"].accessor.unwrap().set,None);
    r.limits.capacity.functions=limit;r.begin_job();r.materialize_native_property(target,"method").unwrap();r.materialize_host_accessor(target,"field",false).unwrap();assert!(matches!(r.objects[target].properties["method"].value.as_value().unwrap(),Value::Function(_)));assert!(r.objects[target].properties["field"].accessor.unwrap().get.is_some());assert!(r.transient_registration_is_empty());
}
