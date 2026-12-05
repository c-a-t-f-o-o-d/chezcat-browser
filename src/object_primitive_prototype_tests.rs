//! Original primitive isPrototypeOf receiver traversal and recovery witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected host read") }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected host write") }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected host call") }
}
fn check(source: &str) {
    let mut r=Runtime::for_test();r.execute(source,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
#[test]
fn object_primitive_prototype_each_primitive_still_performs_proxy_walk() { check(r#"
var f=Object.prototype.isPrototypeOf,calls=0,target={},h={getPrototypeOf:function(t){if(this!==h||t!==target)throw 'trap receiver';calls++;return null;},get ownKeys(){throw 'unrelated keys';},get get(){throw 'unrelated Get';}},p=new Proxy(target,h),values=[7,true,BigInt(7),Symbol(),'',String.fromCharCode(0xD800)];for(var i=0;i<values.length;i++){if(f.call(values[i],p)!==false)throw 'primitive identity';}if(calls!==values.length)throw 'primitive traversal omitted';
"#); }
#[test]
fn object_primitive_prototype_nonobject_argument_precedes_receiver_validation() { check(r#"
var f=Object.prototype.isPrototypeOf;if(f.call(null,7)!==false||f.call(undefined,Symbol())!==false||f.call(null)!==false||f.call(undefined,null)!==false)throw 'argument early return';var calls=0,p=new Proxy({}, {getPrototypeOf:function(){calls++;throw 'not reached';}}),caught;try{f.call(null,p);}catch(e){caught=e;}if(!(caught instanceof TypeError)||calls)throw 'null receiver order';caught=undefined;try{f.call(undefined,p);}catch(e){caught=e;}if(!(caught instanceof TypeError)||calls)throw 'undefined receiver order';
"#); }
#[test]
fn object_primitive_prototype_nullish_forwarding_and_later_proxy_are_live() { check(r#"
var f=Object.prototype.isPrototypeOf,log='',inner=new Proxy({}, {getPrototypeOf:function(){log+='b';return null;}}),target=Object.create(inner),outer=new Proxy(target,{get getPrototypeOf(){log+='a';return undefined;}});if(f.call(false,outer)!==false||log!=='ab')throw 'forwarded walk';log='';var prefix=Object.create(outer);if(f.call(String.fromCharCode(0xDFFF),prefix)!==false||log!=='ab')throw 'later Proxy walk';
"#); }
#[test]
fn object_primitive_prototype_abrupt_marker_and_prior_effects_are_preserved() { check(r#"
var f=Object.prototype.isPrototypeOf,marker={},effects=0,out='unpublished',p=new Proxy({}, {getPrototypeOf:function(){effects++;throw marker;}}),caught;try{out=f.call(7,p);}catch(e){caught=e;}if(caught!==marker||effects!==1||out!=='unpublished')throw 'primitive walk abrupt';caught=undefined;var prefix=Object.create(p);try{f.call(Symbol(),prefix);}catch(e){caught=e;}if(caught!==marker||effects!==2)throw 'later abrupt';
"#); }
#[test]
fn object_primitive_prototype_ordinary_identity_and_live_mutation_remain() { check(r#"
var f=Object.prototype.isPrototypeOf,a={},b={},o=Object.create(a);if(!f.call(a,o)||f.call(o,o)||f.call(a,a)||f.call(b,o))throw 'ordinary identity';var target={},calls=0,p=new Proxy(target,{getPrototypeOf:function(){calls++;Object.setPrototypeOf(target,b);return b;}});if(!f.call(b,p)||calls!==1||Object.getPrototypeOf(target)!==b)throw 'live identity';if(f.call(7,p)!==false||calls!==2)throw 'primitive live mutation';
"#); }
#[test]
fn object_primitive_prototype_cyclic_proxy_step_refusal_and_fresh_job() {
    let mut r=Runtime::for_test();r.execute("var f=Object.prototype.isPrototypeOf,calls=0,h={getPrototypeOf:function(){calls++;return p;}},p=new Proxy({},h),out='unpublished';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
    r.steps=400;
    let error=r.execute("out=f.call(7,p);",&mut NoHost).unwrap_err();assert!(error.contains("Execution step limit reached"),"{error}");assert!(r.transient_registration_is_empty());
    r.begin_job();r.execute("if(!calls||out!=='unpublished')throw 'cycle refusal effects';var before=calls;h.getPrototypeOf=function(){calls++;return null;};out=f.call(7,p);if(out!==false||calls!==before+1)throw 'fresh prototype recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
