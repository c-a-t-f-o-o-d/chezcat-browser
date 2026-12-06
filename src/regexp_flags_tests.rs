//! Original generic RegExp flags accessor, observable ordering and safety tests.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected native read") }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected native write") }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected native call") }
}
fn succeeds(source: &str) {
    let mut runtime = Runtime::for_test();
    assert_eq!(runtime.execute(source, &mut NoHost).unwrap().to_text(), "ok");
    assert!(runtime.transient_registration_is_empty());
}
#[test]
fn regexp_flags_intrinsic_descriptor_and_regular_expression_overrides() {
    succeeds(r#"
var d=Object.getOwnPropertyDescriptor(RegExp.prototype,'flags'),f=d.get;
if(d.enumerable||!d.configurable||d.set!==undefined||typeof f!=='function'||f.name!=='get flags'||f.length!==0)throw 'intrinsic descriptor';
var r=/abc/gimsuy;
if(r.flags!=='gimsuy'||Object.hasOwn(r,'flags')||Object.getOwnPropertyDescriptor(r,'flags')!==undefined)throw 'inherited flags';
Object.defineProperty(r,'flags',{value:'custom',configurable:true});
if(r.flags!=='custom'||r.toString()!=='/abc/custom')throw 'own override';
delete r.flags;if(r.flags!=='gimsuy')throw 'restore inherited';
r.flags='ignored';if(r.flags!=='gimsuy'||Object.hasOwn(r,'flags'))throw 'sloppy assignment';
var refused=false;try{(function(){'use strict';r.flags='refused';})();}catch(e){refused=e.name==='TypeError';}
if(!refused||r.flags!=='gimsuy'||Object.hasOwn(r,'flags'))throw 'strict assignment';

Object.defineProperty(RegExp.prototype,'flags',{value:'replaced',configurable:true});
if(r.flags!=='replaced'||f.call(r)!=='gimsuy')throw 'captured getter';
'ok';"#);
}
#[test]
fn regexp_flags_generic_order_and_boolean_conversion_without_author_hooks() {
    succeeds(r#"
var f=Object.getOwnPropertyDescriptor(RegExp.prototype,'flags').get,names=['hasIndices','global','ignoreCase','multiline','dotAll','unicode','unicodeSets','sticky'];
var log='',o={},truthy={toString:function(){throw 'no ToString';},valueOf:function(){throw 'no ToPrimitive';}};
for(var name of names){(function(key){Object.defineProperty(o,key,{get:function(){if(this!==o)throw 'receiver';log+=key+';';return truthy;}});})(name);}
if(f.call(o)!=='dgimsuvy'||log!==names.join(';')+';')throw 'all Get order';
function target(){};target.global=Symbol('truthy');target.sticky=1;
if(f.call(target)!=='gy'||f.call({})!=='')throw 'generic function';
if(f.call({hasIndices:0,global:-0,ignoreCase:NaN,multiline:null,dotAll:undefined,unicode:'',unicodeSets:false,sticky:BigInt(0)})!=='')throw 'falsy fields';
for(var value of [null,undefined,1,'x',false,Symbol('x'),BigInt(1)]){var caught=false;try{f.call(value);}catch(e){caught=e.name==='TypeError';}if(!caught)throw 'primitive receiver';}
'ok';"#);
}
#[test]
fn regexp_flags_live_proxy_abrupt_identity_and_recovery() {
    succeeds(r#"
var f=Object.getOwnPropertyDescriptor(RegExp.prototype,'flags').get,marker={},log='',p;
p=new Proxy({},{get:function(t,k,r){if(r!==p)throw 'receiver';log+=k+';';if(k==='multiline')throw marker;return true;}});
var caught;try{f.call(p);}catch(e){caught=e;}
if(caught!==marker||log!=='hasIndices;global;ignoreCase;multiline;')throw 'abrupt short circuit';
var o={get hasIndices(){o.sticky=true;return false;}};
if(f.call(o)!=='y')throw 'later property mutation';
var rev=Proxy.revocable({},{});rev.revoke();caught=false;try{f.call(rev.proxy);}catch(e){caught=e.name==='TypeError';}if(!caught||f.call({global:true})!=='g')throw 'revocation recovery';
'ok';"#);
}
#[test]
fn regexp_flags_native_authority_is_checked_between_ordered_reads() {
    struct Native { denied: std::cell::Cell<bool>, revoke: bool, reads: Vec<String> }
    impl Host for Native {
        fn native_access_owner(&self, _: u32) -> Option<u32> { Some(99) }
        fn validate_window_access(&self, _: Option<u32>, _: u32) -> Result<(), String> {
            if self.denied.get() { Err("flags owner denied".into()) } else { Ok(()) }
        }
        fn get(&mut self, id: u32, name: &str) -> Result<Value, String> {
            assert_eq!(id,42); assert!(!self.denied.get()); self.reads.push(name.into());
            if self.revoke { self.denied.set(true); } Ok(Value::Bool(true))
        }
        fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("native write") }
        fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("native call") }
    }
    let mut r=Runtime::for_test();let mut h=Native{denied:std::cell::Cell::new(true),revoke:false,reads:vec![]};
    let fault=r.regexp_flags(Value::Host(42),&mut h).unwrap_err();assert_eq!(fault.message,"flags owner denied");assert!(h.reads.is_empty());
    h.denied.set(false);h.revoke=true;r.begin_job();let fault=r.regexp_flags(Value::Host(42),&mut h).unwrap_err();assert_eq!(fault.message,"flags owner denied");assert_eq!(h.reads,["hasIndices"]);assert!(r.transient_registration_is_empty());
    h.denied.set(false);h.revoke=false;h.reads.clear();r.begin_job();assert_eq!(r.regexp_flags(Value::Host(42),&mut h).unwrap().to_text(),"dgimsuvy");
    assert_eq!(h.reads,["hasIndices","global","ignoreCase","multiline","dotAll","unicode","unicodeSets","sticky"]);assert!(r.transient_registration_is_empty());
}
#[test]
fn regexp_flags_fatal_getter_and_output_refusal_keep_effects_and_recover() {
    let mut r=Runtime::for_test();r.execute("var hits=0,caught=0,finalized=0,tail=0,o={get global(){hits++;while(true){}},get sticky(){tail++;return true;}};",&mut NoHost).unwrap();
    let steps=r.limits.steps;r.limits.steps=2048;r.begin_job();
    let fault=r.execute("try{Object.getOwnPropertyDescriptor(RegExp.prototype,'flags').get.call(o);}catch(e){caught++;}finally{finalized++;}tail++;",&mut NoHost).unwrap_err();assert!(fault.contains("Execution step limit reached"),"{fault}");assert!(r.transient_registration_is_empty());
    r.limits.steps=steps;r.begin_job();r.execute("if(hits!==1||caught||finalized||tail)throw 'fatal effects';var gets=0,p={};for(var key of ['hasIndices','global','ignoreCase','multiline','dotAll','unicode','unicodeSets','sticky'])Object.defineProperty(p,key,{get:function(){gets++;return true;}});",&mut NoHost).unwrap();
    let receiver=r.binding_value(r.global_environment,"p").unwrap();let limit=r.limits.capacity.string_bytes;r.limits.capacity.string_bytes=7;r.begin_job();
    let fault=r.regexp_flags(receiver,&mut NoHost).unwrap_err();assert!(fault.exception.is_none()&&fault.message.contains("String limit"),"{}",fault.message);assert!(r.transient_registration_is_empty());
    r.limits.capacity.string_bytes=limit;r.begin_job();r.execute("if(gets!==8)throw 'all Gets before output refusal';if(/x/g.flags!=='g')throw 'recover';",&mut NoHost).unwrap();assert_eq!(r.call_depth,0);assert!(r.transient_registration_is_empty());
}
