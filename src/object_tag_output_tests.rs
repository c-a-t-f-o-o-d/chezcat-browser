//! Original checked Object tag output and resource-lifetime witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
    fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
    fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
fn check(s:&str){let mut r=Runtime::for_test();r.execute(s,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());}

#[test]
fn object_tag_output_exact_scalar_raw_empty_and_inherited_getters(){check(r#"
var f=Object.prototype.toString,s=Symbol.toStringTag;
for(var tag of ['', 'Ascii','é😀','\ud800','a\udfff\0😀z']){var calls=0,proto={},o=Object.create(proto);Object.defineProperty(proto,s,{get:function(){calls++;if(this!==o)throw 'receiver';return tag;}});var out=f.call(o);if(out!=='[object '+tag+']'||out.length!==tag.length+9||calls!==1)throw 'exact tag';for(var i=0;i<tag.length;i++)if(out.charCodeAt(i+8)!==tag.charCodeAt(i))throw 'unit';}
"#);}

#[test]
fn object_tag_output_only_string_override_and_unchanged_fallback_brands(){check(r#"
var f=Object.prototype.toString,s=Symbol.toStringTag,probes=0,poison={toString:function(){probes++;throw 'conversion';},valueOf:function(){probes++;throw 'conversion';}};
for(var tag of [undefined,null,1,false,BigInt(1),Symbol(),poison,new String('Wrong')]){var o={};o[s]=tag;if(f.call(o)!=='[object Object]')throw 'non-string override';}
for(var pair of [[undefined,'Undefined'],[null,'Null'],[1,'Number'],[true,'Boolean'],['x','String'],[[], 'Array'],[function(){},'Function'],[new Error(),'Error'],[Error.prototype,'Object'],[new Date(0),'Date']])if(f.call(pair[0])!=='[object '+pair[1]+']')throw 'fallback';if(probes)throw 'coercion probe';
"#);}

#[test]
fn object_tag_output_proxy_revocation_captures_current_tag_and_later_rejects(){check(r#"
var f=Object.prototype.toString,s=Symbol.toStringTag,calls=0,pair=Proxy.revocable({},{get:function(t,k,r){if(k!==s||r!==pair.proxy)throw 'trap identity';calls++;pair.revoke();return '\ud800';}});
if(f.call(pair.proxy)!=='[object \ud800]'||calls!==1)throw 'captured tag';var caught;try{f.call(pair.proxy);}catch(e){caught=e;}if(!(caught instanceof TypeError)||calls!==1)throw 'later revoked tag';
var marker={},o={};Object.defineProperty(o,s,{get:function(){calls++;throw marker;}});caught=undefined;try{f.call(o);}catch(e){caught=e;}if(caught!==marker||calls!==2)throw 'getter identity';
"#);}

#[test]
fn object_tag_output_exact_byte_workspace_copy_step_refusals_and_refunds(){
    for tag in [Value::String("abc".into()),Value::StringUnits(vec![0xd800])] {
        let mut r=Runtime::for_test();let bytes=r.value_bytes;let cap=r.limits.capacity;let heap=r.limits.heap;
        let expected_bytes=if matches!(&tag,Value::String(_)){12}else{20};
        r.limits.capacity.string_bytes=expected_bytes;r.begin_job();let out=r.object_tag_output(&tag).unwrap();assert_eq!(out.bytes(),expected_bytes);assert_eq!(r.value_bytes,bytes);
        for mode in ["string","workspace","copy","steps","mid-output"] {
            r.limits.capacity=cap;r.limits.heap=heap;r.begin_job();
            match mode {"string"=>r.limits.capacity.string_bytes=expected_bytes-1,"workspace"=>r.limits.heap.retained_values=bytes,"copy"=>r.copy_bytes=0,"steps"=>r.steps=0,_=>r.steps=if matches!(&tag,Value::String(_)){20}else{14}}
            let fault=r.object_tag_output(&tag).unwrap_err();assert!(fault.exception.is_none(),"{mode}: {}",fault.message);assert_eq!(r.value_bytes,bytes,"{mode}");assert!(r.transient_registration_is_empty());
        }
        r.limits.capacity=cap;r.limits.heap=heap;r.begin_job();assert_eq!(r.object_tag_output(&tag).unwrap().bytes(),expected_bytes);assert_eq!(r.value_bytes,bytes);
    }
}

#[test]
fn object_tag_output_public_method_checks_retained_workspace_and_recovers(){
    let mut r=Runtime::for_test();r.execute("var o={};o[Symbol.toStringTag]='abc';Object.prototype.toString.call({});",&mut NoHost).unwrap();let o=r.binding_value(r.global_environment,"o").unwrap();let bytes=r.value_bytes;let heap=r.limits.heap;
    r.limits.heap.retained_values=bytes;r.begin_job();let fault=r.object_method("toString",o.clone(),&[],&mut NoHost).unwrap_err();assert!(fault.message.contains("Object tag formatting workspace limit"),"{}",fault.message);assert_eq!(r.value_bytes,bytes);assert!(r.transient_registration_is_empty());
    r.limits.heap=heap;r.begin_job();assert_eq!(r.object_method("toString",o,&[],&mut NoHost).unwrap().to_text(),"[object abc]");assert!(r.transient_registration_is_empty());
}

#[test]
fn object_tag_output_getter_publication_is_not_refunded_on_output_refusal(){
    fn prepared()->Runtime {let mut r=Runtime::for_test();r.execute("var published,o={};Object.defineProperty(o,Symbol.toStringTag,{configurable:true,get:function(){published={kept:'persist'};return 'abc';}});Object.prototype.toString.call({});",&mut NoHost).unwrap();r.collect_in_test().unwrap();r}
    let mut reference=prepared();let o=reference.binding_value(reference.global_environment,"o").unwrap();reference.get_symbol_property(o,reference.symbol_to_string_tag.unwrap(),&mut NoHost).unwrap();let occupied=reference.value_bytes;
    let mut r=prepared();let o=r.binding_value(r.global_environment,"o").unwrap();let before=r.value_bytes;let heap=r.limits.heap;assert!(occupied>before);
    r.limits.heap.retained_values=occupied;r.begin_job();let fault=r.object_method("toString",o,&[],&mut NoHost).unwrap_err();assert!(fault.message.contains("Object tag formatting workspace limit"),"{}",fault.message);assert_eq!(r.value_bytes,occupied);assert!(r.transient_registration_is_empty());
    r.limits.heap=heap;r.begin_job();r.execute("if(published.kept!=='persist')throw 'lost publication';Object.defineProperty(o,Symbol.toStringTag,{value:'ready'});if(Object.prototype.toString.call(o)!=='[object ready]')throw 'recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn object_tag_output_borrowed_intrinsic_realm_restores_caller_and_error_identity(){
    let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();
    for name in ["Object","TypeError"] {let value=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,name)).unwrap();r.define_global(&format!("Child{name}"),value).unwrap();}
    r.execute(r#"var f=ChildObject.prototype.toString,o={};o[Symbol.toStringTag]='\ud800';if(f.call(o)!=='[object \ud800]')throw 'raw realm';var marker={},caught;Object.defineProperty(o,Symbol.toStringTag,{get:function(){throw marker;}});try{f.call(o);}catch(e){caught=e;}if(caught!==marker)throw 'abrupt identity';var pair=Proxy.revocable({},{});pair.revoke();caught=undefined;try{f.call(pair.proxy);}catch(e){caught=e;}if(!(caught instanceof ChildTypeError)||Object.getPrototypeOf([])!==Array.prototype)throw 'realm restore';"#,&mut NoHost).unwrap();assert_eq!(r.active_realm,None);assert_eq!(r.global_environment,0);assert!(r.transient_registration_is_empty());
}

#[test]
fn object_tag_output_fatal_getter_preserves_effects_and_fresh_job_roots(){
    let mut r=Runtime::for_test();r.execute("var published,o={};Object.defineProperty(o,Symbol.toStringTag,{configurable:true,get:function(){published={kept:7};while(true){}}});Object.prototype.toString.call({});",&mut NoHost).unwrap();let steps=r.limits.steps;r.limits.steps=2048;r.begin_job();let fault=r.execute("Object.prototype.toString.call(o);",&mut NoHost).unwrap_err();assert!(fault.contains("2048"),"{fault}");assert!(r.transient_registration_is_empty());r.limits.steps=steps;r.begin_job();
    r.execute("if(published.kept!==7)throw 'lost effect';Object.defineProperty(o,Symbol.toStringTag,{value:'ready'});if(Object.prototype.toString.call(o)!=='[object ready]')throw 'recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
