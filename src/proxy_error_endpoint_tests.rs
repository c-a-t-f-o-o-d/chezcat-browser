//! Original ordinary Error Proxy endpoint and private-brand witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
    fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
    fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
fn succeeds(s:&str){let mut r=Runtime::for_test();r.execute(s,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());}

#[test]
fn proxy_error_endpoint_all_constructors_and_prototypes_create_without_hooks(){succeeds(r#"
var hooks=0;for(var C of [Error,EvalError,RangeError,ReferenceError,SyntaxError,TypeError,URIError,AggregateError]){var genuine=C===AggregateError?new C([]):new C();for(var endpoint of [genuine,C.prototype]){var handler=new Error();Object.defineProperty(handler,'get',{get:function(){hooks++;throw 'creation hook';}});var p=new Proxy(endpoint,handler),q=new Proxy({},endpoint);if(p===endpoint||q===endpoint||Error.isError(p)||Error.isError(q))throw 'wrapper brand/identity';}if(!Error.isError(genuine)||Error.isError(C.prototype))throw 'target brand';}if(hooks)throw 'creation observed handler';
"#);}

#[test]
fn proxy_error_endpoint_handler_traps_keep_exact_identity_and_live_target(){succeeds(r#"
var target=new TypeError('first'),handler=new Error(),trace='',p;handler.get=function(t,k,r){if(this!==handler||t!==target||r!==p)throw 'get inputs';trace+='g';return Reflect.get(t,k,r);};handler.set=function(t,k,v,r){if(this!==handler||t!==target||r!==p)throw 'set inputs';trace+='s';t[k]=v;return true;};p=new Proxy(target,handler);if(p.message!=='first')throw 'initial';target.message='second';if(p.message!=='second')throw 'live target';p.message='third';if(target.message!=='third'||trace!=='ggs'||Error.isError(p)||!Error.isError(target))throw 'identity';
"#);}

#[test]
fn proxy_error_endpoint_ordinary_forwarding_keys_descriptors_prototypes_and_integrity(){succeeds(r#"
var target=new Error('m'),p=new Proxy(target,new TypeError()),symbol=Symbol('key');p.x=1;Object.defineProperty(p,'y',{value:2,writable:true,enumerable:true,configurable:true});p[symbol]=3;var keys=Reflect.ownKeys(p);if(keys.length!==4||keys[0]!=='message'||keys[1]!=='x'||keys[2]!=='y'||keys[3]!==symbol||!Reflect.has(p,'message')||p.y!==2||p[symbol]!==3)throw 'forwarded fields';var d=Object.getOwnPropertyDescriptor(p,'message');if(d.value!=='m'||d.enumerable||!d.writable||!d.configurable)throw 'descriptor';delete p.x;if(Object.hasOwn(target,'x'))throw 'delete';var proto={inherited:7};Object.setPrototypeOf(p,proto);if(Object.getPrototypeOf(target)!==proto||p.inherited!==7||!Error.isError(target)||Error.isError(p))throw 'prototype/brand';Object.freeze(p);if(!Object.isFrozen(target)||!Object.isFrozen(p)||Object.isExtensible(p))throw 'integrity';
"#);}

#[test]
fn proxy_error_endpoint_brand_never_unwraps_or_probes_and_tags_still_read_once(){succeeds(r#"
var calls=0,target=new Error(),handler={get:function(){calls++;throw 'brand probe';},getPrototypeOf:function(){calls++;throw 'brand prototype';}},p=new Proxy(target,handler);if(Error.isError(p)||calls||!Error.isError(target))throw 'brand probes';
var tag=Object.prototype.toString;handler.get=function(t,k,r){if(k!==Symbol.toStringTag)throw 'tag key';calls++;return undefined;};if(tag.call(p)!=='[object Object]'||calls!==1)throw 'default proxy tag';handler.get=function(){calls++;return 'Error\ud800';};if(tag.call(p)!=='[object Error\ud800]'||calls!==2||Error.isError(p))throw 'explicit tag';var marker={},caught;handler.get=function(){calls++;throw marker;};try{tag.call(p);}catch(e){caught=e;}if(caught!==marker||calls!==3)throw 'tag abrupt';
"#);}

#[test]
fn proxy_error_endpoint_generic_error_formatting_observes_proxy_receiver_and_order(){succeeds(r#"
var target=new Error(),trace='',p,handler={get:function(t,k,r){if(t!==target||r!==p)throw 'receiver';trace+='g'+k+';';return Reflect.get(t,k,r);}};target.name={toString:function(){trace+='n;';target.message='changed';return 'Named';}};p=new Proxy(target,handler);if(Error.prototype.toString.call(p)!=='Named: changed'||trace!=='gname;n;gmessage;')throw 'format order';var marker={},caught;trace='';handler.get=function(t,k){trace+=k;throw marker;};try{Error.prototype.toString.call(p);}catch(e){caught=e;}if(caught!==marker||trace!=='name')throw 'format abrupt';
"#);}

#[test]
fn proxy_error_endpoint_live_invariants_keep_fixed_target_fields(){succeeds(r#"
var target=new Error(),handler={},p=new Proxy(target,handler);Object.defineProperty(target,'message',{value:'fixed',writable:false,configurable:false});handler.get=function(){return 'wrong';};var caught;try{p.message;}catch(e){caught=e;}if(!(caught instanceof TypeError)||target.message!=='fixed'||!Error.isError(target))throw 'get invariant';handler.has=function(){return false;};caught=undefined;try{'message' in p;}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'has invariant';handler.ownKeys=function(){return [];};caught=undefined;try{Reflect.ownKeys(p);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'keys invariant';
"#);}

#[test]
fn proxy_error_endpoint_actual_intrinsic_realms_keep_target_brand_only(){
    let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();let values=r.with_intrinsic_realm(Some(realm),|r|["Error","TypeError"].iter().map(|name|r.binding_value(r.global_environment,name).map(|v|(*name,v))).collect::<Result<Vec<_>,_>>()).unwrap();for(name,value)in values{r.define_global(&format!("Child{name}"),value).unwrap();}r.execute(r#"var target=new ChildTypeError('foreign'),handler=new ChildError(),p=new Proxy(target,handler);if(p.message!=='foreign'||!Error.isError(target)||!ChildError.isError(target)||Error.isError(p)||ChildError.isError(p)||Object.prototype.toString.call(p)!=='[object Object]')throw 'realm brand';if(Object.getPrototypeOf(p)!==ChildTypeError.prototype||Object.getPrototypeOf([])!==Array.prototype)throw 'realm prototype';"#,&mut NoHost).unwrap();assert_eq!(r.active_realm,None);assert_eq!(r.global_environment,0);assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_error_endpoint_record_edges_retain_error_targets_handlers_and_callbacks(){
    let mut r=Runtime::for_capacity_test();r.execute("var target=new Error(),handler=new TypeError(),proxy;target.callback=function(){return 71;};handler.get=function(){return 73;};",&mut NoHost).unwrap();let target=r.environment(r.global_environment).bindings["target"].value.clone().unwrap();let handler=r.environment(r.global_environment).bindings["handler"].value.clone().unwrap();let (Value::Object(t),Value::Object(h))=(&target,&handler)else{panic!("endpoints")};let t=*t;let h=*h;let Value::Function(callback)=r.get_property_with_host(t,"callback",&mut NoHost).unwrap()else{panic!("callback")};let Value::Function(trap)=r.get_property_with_host(h,"get",&mut NoHost).unwrap()else{panic!("trap")};let proxy=r.new_ordinary_proxy(&target,&handler).unwrap();let Value::Object(p)=proxy else{panic!("proxy")};assert_eq!(r.objects[p].proxy,Some(proxy_objects::ProxyData{target:t,handler:h}));assert!(!r.objects[p].error_data&&r.objects[t].error_data&&r.objects[h].error_data);r.store_binding(r.global_environment,"proxy",proxy,false).unwrap();r.execute("target=null;handler=null;",&mut NoHost).unwrap();for graph in [r.mark_root_graph(&[],true,true).unwrap(),r.mark_scope_candidate_comparison(true).unwrap(),r.mark_persistent_functions(&[],true).unwrap()]{assert!(graph.objects[p]&&graph.objects[t]&&graph.objects[h]);assert!(graph.functions[callback]&&graph.functions[trap]);}r.execute("if(proxy.anything!==73||Error.isError(proxy))throw 'retained proxy';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_error_endpoint_existing_exotic_guards_and_record_resource_refusals_remain(){
    let mut r=Runtime::for_test();r.execute("var target=new Error(),handler=new TypeError(),exotic=[[],new Date(0),/x/,new Map(),new Set(),new Uint8Array(1),new String('x')];",&mut NoHost).unwrap();let target=r.binding_value(r.global_environment,"target").unwrap();let handler=r.binding_value(r.global_environment,"handler").unwrap();let Value::Object(exotic)=r.binding_value(r.global_environment,"exotic").unwrap()else{panic!("exotic")};for i in 0..7{let value=r.own_property(exotic,&i.to_string()).unwrap();assert!(r.new_ordinary_proxy(&value,&handler).is_err());assert!(r.new_ordinary_proxy(&target,&value).is_err());}assert!(r.new_ordinary_proxy(&Value::Host(77),&handler).is_err());let nested=r.new_ordinary_proxy(&target,&handler).unwrap();assert!(r.new_ordinary_proxy(&nested,&handler).is_err());let before=(r.objects.len(),r.functions.len(),r.properties,r.value_bytes);for mode in ["objects","retained","copy","steps"]{let heap=r.limits.heap;r.begin_job();match mode{"objects"=>r.limits.heap.objects=r.objects.len(),"retained"=>r.limits.heap.retained_values=r.value_bytes,"copy"=>r.copy_bytes=0,_=>r.steps=0};assert!(r.new_ordinary_proxy(&target,&handler).is_err(),"{mode}");assert_eq!((r.objects.len(),r.functions.len(),r.properties,r.value_bytes),before,"{mode}");r.limits.heap=heap;}r.begin_job();assert!(r.new_ordinary_proxy(&target,&handler).is_ok());assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_error_endpoint_fatal_error_handler_callback_restores_roots_and_prior_effects(){
    let mut r=Runtime::for_test();r.execute("var published,target=new Error(),handler=new Error(),p=new Proxy(target,handler);handler.get=function(){published={kept:7};while(true){}};",&mut NoHost).unwrap();let steps=r.limits.steps;r.limits.steps=2048;r.begin_job();let fault=r.execute("p.x;",&mut NoHost).unwrap_err();assert!(fault.contains("2048"),"{fault}");assert!(r.transient_registration_is_empty());r.limits.steps=steps;r.begin_job();r.execute("delete handler.get;target.x=9;if(published.kept!==7||p.x!==9||Error.isError(p)||!Error.isError(target))throw 'fatal recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
