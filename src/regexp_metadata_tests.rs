//! Original RegExp metadata descriptor, branding, realm and exact-source tests.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected native read") }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected native write") }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected native call") }
}
fn succeeds(source: &str) {
    let mut r=Runtime::for_test();assert_eq!(r.execute(source,&mut NoHost).unwrap().to_text(),"ok");
    assert!(r.transient_registration_is_empty());
}
#[test]
fn regexp_metadata_real_descriptors_and_intrinsic_prototype_exceptions() {
    succeeds(r#"
var names=['source','global','ignoreCase','multiline','dotAll','sticky','unicode','unicodeSets','hasIndices'],r=/a/gimsuy;
for(var name of names){var d=Object.getOwnPropertyDescriptor(RegExp.prototype,name),again=Object.getOwnPropertyDescriptor(RegExp.prototype,name);
 if(!d||d.enumerable||!d.configurable||d.set!==undefined||typeof d.get!=='function'||d.get!==again.get||d.get.name!=='get '+name||d.get.length!==0)throw 'descriptor';
 if(Object.hasOwn(r,name)||Object.getOwnPropertyDescriptor(r,name)!==undefined)throw 'not own';
 if(d.get.call(RegExp.prototype)!==(name==='source'?'(?:)':undefined))throw 'intrinsic exception';
}
if(r.source!=='a'||!r.global||!r.ignoreCase||!r.multiline||!r.dotAll||!r.sticky||!r.unicode||r.unicodeSets||r.hasIndices)throw 'actual state';
if(!/a/v.unicodeSets||/a/v.unicode||/a/.global)throw 'individual bits';
'ok';"#);
}
#[test]
fn regexp_metadata_internal_brand_rejects_impostors_without_hooks() {
    succeeds(r#"
var names=['source','global','ignoreCase','multiline','dotAll','sticky','unicode','unicodeSets','hasIndices'],hits=0;
var fake={toString:function(){hits++;throw 'conversion';}},proxy=new Proxy(Object.create(RegExp.prototype),{get:function(){hits++;throw 'trap';}});
for(var name of names){var get=Object.getOwnPropertyDescriptor(RegExp.prototype,name).get;
 for(var value of [undefined,null,true,1,'a',Symbol('a'),BigInt(1),fake,function(){},Object.create(RegExp.prototype),proxy]){
  var caught=false;try{get.call(value);}catch(e){caught=e.name==='TypeError';}if(!caught||hits)throw 'internal brand';
 }
 if(get.call(/b/g)!==(name==='source'?'b':name==='global'))throw 'branded success';
}
'ok';"#);
}
#[test]
fn regexp_metadata_own_shadowing_deletion_and_captured_getters_keep_internal_data() {
    succeeds(r#"
var r=/a/g,source=Object.getOwnPropertyDescriptor(RegExp.prototype,'source').get,global=Object.getOwnPropertyDescriptor(RegExp.prototype,'global').get;
Object.defineProperty(r,'source',{value:'override',configurable:true});Object.defineProperty(r,'global',{value:false,configurable:true});
if(r.source!=='override'||r.global!==false||source.call(r)!=='a'||global.call(r)!==true)throw 'own shadow';
delete r.source;delete r.global;if(r.source!=='a'||!r.global)throw 'inherit restore';
r.source='ignored';r.global=false;if(Object.hasOwn(r,'source')||Object.hasOwn(r,'global')||r.source!=='a'||!r.global)throw 'sloppy setter';
var refused=0;for(var name of ['source','global']){try{(function(key){'use strict';r[key]='refused';})(name);}catch(e){if(e.name==='TypeError')refused++;else throw e;}}
if(refused!==2)throw 'strict setter';
Object.defineProperty(RegExp.prototype,'source',{value:'changed',configurable:true});
if(r.source!=='changed'||source.call(r)!=='a'||!r.test('a'))throw 'captured source and matcher state';
'ok';"#);
}
#[test]
fn regexp_metadata_source_reuses_escaped_pattern_and_exact_lone_units() {
    succeeds(r#"
var get=Object.getOwnPropertyDescriptor(RegExp.prototype,'source').get;
if(get.call(new RegExp(''))!=='(?:)'||get.call(new RegExp('/\n\r\u2028\u2029'))!=='\\/\\n\\r\\u2028\\u2029')throw 'escaped source';
var raw='\ud800x\udfff',r=new RegExp(raw),text=get.call(r);
if(text!==raw||text.charCodeAt(0)!==0xd800||text.charCodeAt(2)!==0xdfff||!r.test(raw))throw 'exact original units';
'ok';"#);
}
#[test]
fn regexp_metadata_actual_callee_realms_own_prototype_exception_and_error() {
    let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();
    let (constructor,error)=r.with_intrinsic_realm(Some(realm),|r|Ok((r.binding_value(r.global_environment,"RegExp")?,r.binding_value(r.global_environment,"TypeError")?))).unwrap();
    r.define_global("ChildRegExp",constructor).unwrap();r.define_global("ChildTypeError",error).unwrap();
    r.execute(r#"
var main=Object.getOwnPropertyDescriptor(RegExp.prototype,'source').get,child=Object.getOwnPropertyDescriptor(ChildRegExp.prototype,'source').get;
if(main===child||main.call(RegExp.prototype)!=='(?:)'||child.call(ChildRegExp.prototype)!=='(?:)'||child.call(/a/)!=='a'||main.call(new ChildRegExp('b'))!=='b')throw 'actual realms';
var caught=false;try{child.call(RegExp.prototype);}catch(e){caught=e instanceof ChildTypeError&&!(e instanceof TypeError);}if(!caught)throw 'callee source exception and error realm';
var flag=Object.getOwnPropertyDescriptor(ChildRegExp.prototype,'global').get;caught=false;
try{flag.call(RegExp.prototype);}catch(e){caught=e instanceof ChildTypeError;}if(!caught||flag.call(ChildRegExp.prototype)!==undefined||flag.call(/a/g)!==true)throw 'callee flag';
"#,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
#[test]
fn regexp_metadata_native_impostor_and_source_copy_refusal_recover() {
    let mut r=Runtime::for_test();
    let error=r.regexp_metadata("source",Value::Host(42)).unwrap_err();assert!(error.exception.is_some());
    let receiver=r.execute("/long_source/g;",&mut NoHost).unwrap();r.begin_job();r.copy_bytes=0;
    let error=r.regexp_metadata("source",receiver.clone()).unwrap_err();assert!(error.exception.is_none());assert!(error.message.contains("String/copy work limit"),"{}",error.message);
    assert!(r.transient_registration_is_empty());r.begin_job();assert_eq!(r.regexp_metadata("source",receiver).unwrap().to_text(),"long_source");assert!(r.transient_registration_is_empty());
}

#[test]
fn regexp_source_line_terminators_round_trip_through_native_getter_and_literal() {
    // Only this literal round-trip fixture authorizes dynamic compilation.
    // All native access remains forbidden, as in the other metadata tests.
    struct LiteralHost(usize);
    impl Host for LiteralHost {
        fn allow_eval(&mut self) -> Result<bool, String> { self.0 += 1; Ok(true) }
        fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected native read") }
        fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected native write") }
        fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected native call") }
    }
    let mut runtime = Runtime::for_test();
    let mut host = LiteralHost(0);
    let value = runtime.execute(r#"
var lines=['\n','\r','\u2028','\u2029'],escapes=['\\n','\\r','\\u2028','\\u2029'];
for(var i=0;i<lines.length;i++){
 var r=new RegExp('\\'+lines[i],'g'),source=r.source;
 if(source!==escapes[i]||r.toString()!=='/'+escapes[i]+'/g')throw 'literal-safe source';
 var literal=Function('return /'+source+'/g;')(),copy=new RegExp(source,'g');
 if(!r.test(lines[i])||!literal.test(lines[i])||!copy.test(lines[i]))throw 'roundtrip match';
 var cls=new RegExp('[\\'+lines[i]+']');if(cls.source!=='['+escapes[i]+']'||!cls.test(lines[i]))throw 'class';
 for(var flag of ['u','v']){var refused=false;try{new RegExp('\\'+lines[i],flag);}catch(e){refused=e.name==='SyntaxError';}if(!refused)throw 'unicode identity escape';}
}
var mixed=new RegExp('\\\r\n');if(mixed.source!=='\\r\\n'||!mixed.test('\r\n'))throw 'CRLF';
'ok';"#, &mut host).unwrap();
    assert_eq!(value.to_text(), "ok");
    assert_eq!(host.0, 4);
    assert!(runtime.transient_registration_is_empty());
}
