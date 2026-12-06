//! Original legacy RegExp compile state, conversion and resource witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected native read") }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected native write") }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected native call") }
}
fn succeeds(source: &str) {
    let mut runtime=Runtime::for_test();
    assert_eq!(runtime.execute(source,&mut NoHost).unwrap().to_text(),"ok");
    assert!(runtime.transient_registration_is_empty());
}
#[test]
fn regexp_compile_descriptor_identity_and_reinitialization() {
    succeeds(r#"
var d=Object.getOwnPropertyDescriptor(RegExp.prototype,'compile'),r=/old/g,alias=r;
if(!d.writable||d.enumerable||!d.configurable||d.value.name!=='compile'||d.value.length!==2)throw 'descriptor';
r.lastIndex=9;r.extra='kept';if(r.compile('new','im')!==r||alias!==r||r.source!=='new'||r.flags!=='im'||r.lastIndex!==0||r.extra!=='kept')throw 'reset';
if(!r.test('NEW')||r.test('old'))throw 'new matcher';
if(r.compile()!==r||r.source!=='(?:)'||r.flags!==''||r.lastIndex!==0)throw 'empty';
'ok';"#);
}
#[test]
fn regexp_compile_internal_brand_precedes_all_conversion_and_pattern_hooks() {
    succeeds(r#"
var compile=RegExp.prototype.compile,hits=0,arg={toString:function(){hits++;throw 'conversion';}};
for(var value of [undefined,null,1,'x',{},function(){},RegExp.prototype,Object.create(RegExp.prototype),new Proxy({}, {get:function(){hits++;throw 'trap';}})]){
 var caught=false;try{compile.call(value,arg,arg);}catch(e){caught=e.name==='TypeError';}if(!caught||hits)throw 'brand first';
}
var r=/old/,p=/new/gi;p.lastIndex=7;
Object.defineProperty(p,'source',{get:function(){hits++;throw 'source';}});Object.defineProperty(p,'flags',{get:function(){hits++;throw 'flags';}});
if(r.compile(p)!==r||r.source!=='new'||r.flags!=='gi'||r.lastIndex!==0||p.lastIndex!==7||hits)throw 'internal state';
var caught=false;try{r.compile(p,arg);}catch(e){caught=e.name==='TypeError';}if(!caught||hits||r.source!=='new')throw 'flags rejection';
p.compile('other');if(r.source!=='new'||Object.getOwnPropertyDescriptor(RegExp.prototype,'source').get.call(p)!=='other'||hits)throw 'independent matcher ownership';
'ok';"#);
}
#[test]
fn regexp_compile_ordered_conversion_abrupt_and_reentrant_effects() {
    succeeds(r#"
var r=/old/g,order='',mark={},p={toString:function(){order+='p';return 'next';},valueOf:function(){throw 'wrong hint';}},f={toString:function(){order+='f';return 'i';}};
if(r.compile(p,f)!==r||order!=='pf'||r.source!=='next'||r.flags!=='i')throw 'ordered conversion';
order='';p.toString=function(){order+='p';throw mark;};var caught=false;
try{r.compile(p,f);}catch(e){caught=e===mark;}if(!caught||order!=='p'||r.source!=='next')throw 'pattern abrupt';
order='';p.toString=function(){order+='p';r.compile('inner','g');return 'outer';};f.toString=function(){order+='f';throw mark;};caught=false;
try{r.compile(p,f);}catch(e){caught=e===mark;}if(!caught||order!=='pf'||r.source!=='inner'||r.flags!=='g')throw 'reentrant effects';
order='';var fake={toString:function(){order+='p';return 'plain';}};
if(r.compile(fake).source!=='plain'||order!=='p')throw 'ordinary pattern conversion';
'ok';"#);
}
#[test]
fn regexp_compile_syntax_failure_and_throwing_last_index_have_distinct_commit_points() {
    succeeds(r#"
var r=/old/g;r.lastIndex=3;
for(var pair of [['(','g'],['new','gg'],['new','uv'],['new','bad']]){
 var caught=false;try{r.compile(pair[0],pair[1]);}catch(e){caught=e.name==='SyntaxError';}if(!caught||r.source!=='old'||r.flags!=='g'||r.lastIndex!==3)throw 'parse failure state';
}
Object.defineProperty(r,'lastIndex',{writable:false});var caught=false;try{r.compile('new','i');}catch(e){caught=e.name==='TypeError';}
if(!caught||r.source!=='new'||r.flags!=='i'||r.lastIndex!==3||!r.test('NEW'))throw 'publication before reset';
var zero=/a/;Object.defineProperty(zero,'lastIndex',{writable:false});caught=false;try{zero.compile('b');}catch(e){caught=e.name==='TypeError';}
if(!caught||zero.source!=='b'||zero.lastIndex!==0)throw 'same value Set still throws';
'ok';"#);
}
#[test]
fn regexp_compile_raw_utf16_and_actual_cross_realm_receiver() {
    let mut runtime=Runtime::for_capacity_test();let realm=runtime.allocate_intrinsic_realm().unwrap();
    let (constructor,error)=runtime.with_intrinsic_realm(Some(realm),|r|Ok((r.binding_value(r.global_environment,"RegExp")?,r.binding_value(r.global_environment,"TypeError")?))).unwrap();
    runtime.define_global("ChildRegExp",constructor).unwrap();runtime.define_global("ChildTypeError",error).unwrap();
    runtime.execute(r#"
var r=/old/,child=new ChildRegExp('child','g'),compile=ChildRegExp.prototype.compile;
if(compile.call(r,child)!==r||r.source!=='child'||r.flags!=='g')throw 'borrowed realm';
var raw='\ud800x\udfff';r.compile(raw);if(r.source!==raw||!r.test(raw))throw 'raw units';
var caught=false;try{compile.call({},'a');}catch(e){caught=e instanceof ChildTypeError&&!(e instanceof TypeError);}if(!caught)throw 'callee error realm';
"#,&mut NoHost).unwrap();assert!(runtime.transient_registration_is_empty());
}
#[test]
fn regexp_compile_work_and_retention_refusals_preserve_state_and_recover() {
    let mut runtime=Runtime::for_test();runtime.execute("var r=/old/g;r.lastIndex=2;",&mut NoHost).unwrap();
    let Value::Object(id)=runtime.execute("r;",&mut NoHost).unwrap() else {panic!("RegExp object")};
    runtime.begin_job();runtime.copy_bytes=0;
    let error=runtime.regexp_compile(id,&[Value::String("new".into())],&mut NoHost).unwrap_err();assert!(error.exception.is_none());assert!(error.message.contains("String/copy work limit"));
    assert_eq!(runtime.objects[id].regexp.as_ref().unwrap().source,"old");assert!(runtime.transient_registration_is_empty());
    runtime.begin_job();let prior=runtime.limits.capacity.retained_regexp;runtime.limits.capacity.retained_regexp=runtime.retained_regexp;
    let error=runtime.regexp_compile(id,&[Value::String("new".into())],&mut NoHost).unwrap_err();assert!(error.exception.is_none());assert!(error.message.contains("Retained regexp limit"));
    assert_eq!(runtime.objects[id].regexp.as_ref().unwrap().source,"old");assert!(runtime.transient_registration_is_empty());
    runtime.limits.capacity.retained_regexp=prior;runtime.begin_job();runtime.regexp_compile(id,&[Value::String("new".into())],&mut NoHost).unwrap();
    assert_eq!(runtime.objects[id].regexp.as_ref().unwrap().source,"new");assert!(runtime.transient_registration_is_empty());
}

#[test]
fn regexp_compile_replacement_reclaims_only_unshared_dynamic_matchers() {
    let mut runtime=Runtime::for_test();
    let Value::Object(id)=runtime.execute("var r=new RegExp('old');r;",&mut NoHost).unwrap() else {panic!("RegExp object")};
    assert_eq!(Rc::strong_count(runtime.objects[id].regexp.as_ref().unwrap()),1);
    let footprint=runtime.retained_regexp;let original_limit=runtime.limits.capacity.retained_regexp;
    runtime.limits.capacity.retained_regexp=footprint;
    for i in 0..32 {
        runtime.begin_job();
        runtime.regexp_compile(id,&[Value::String(if i%2==0 {"new"}else{"old"}.into())],&mut NoHost).unwrap();
        assert_eq!(runtime.retained_regexp,footprint);
    }
    runtime.limits.capacity.retained_regexp=original_limit;
    runtime.execute("var peer=new RegExp(r);",&mut NoHost).unwrap();
    runtime.limits.capacity.retained_regexp=footprint;
    runtime.begin_job();let error=runtime.regexp_compile(id,&[Value::String("new".into())],&mut NoHost).unwrap_err();
    assert!(error.message.contains("Retained regexp limit"));assert_eq!(runtime.retained_regexp,footprint);
    assert_eq!(runtime.objects[id].regexp.as_ref().unwrap().source,"old");
    runtime.limits.capacity.retained_regexp=footprint*2;runtime.begin_job();
    runtime.regexp_compile(id,&[Value::String("new".into())],&mut NoHost).unwrap();assert_eq!(runtime.retained_regexp,footprint*2);
    let peer=runtime.execute("peer;",&mut NoHost).unwrap();runtime.begin_job();
    runtime.regexp_compile(id,&[peer],&mut NoHost).unwrap();assert_eq!(runtime.retained_regexp,footprint);
    assert!(runtime.transient_registration_is_empty());
}

#[test]
fn regexp_compile_split_snapshot_retention_recovers_on_success_and_abrupt_limit() {
    let mut runtime=Runtime::for_test();runtime.execute("var r=new RegExp('old'),mark={};",&mut NoHost).unwrap();
    let footprint=runtime.retained_regexp;runtime.limits.capacity.retained_regexp=footprint*2;
    for i in 0..16 {
        let script=if i%2==0 {
            "var parts='x'.split(r,{valueOf:function(){r.compile('new');return 0;}});if(parts.length!==0)throw 'zero';"
        }else{
            "var caught=false;try{'x'.split(r,{valueOf:function(){r.compile('old');throw mark;}});}catch(e){caught=e===mark;}if(!caught)throw 'abrupt';"
        };
        runtime.execute(script,&mut NoHost).unwrap();
        assert_eq!(runtime.retained_regexp,footprint);
        assert!(runtime.transient_registration_is_empty());
    }
    runtime.execute("r.compile({toString:function(){r.compile('new');return 'end';}});if(r.source!=='end')throw 'reentrant';",&mut NoHost).unwrap();
    assert_eq!(runtime.retained_regexp,footprint);
}
