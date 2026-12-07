//! Original generic native search protocol ordering and restoration witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
fn runtime()->Runtime{let mut r=Runtime::for_capacity_test();r.execute("Array;RegExp;Symbol;",&mut NoHost).unwrap();r.begin_job();r}
fn clean(r:&Runtime){assert!(r.transient_registration_is_empty());assert_eq!(r.call_depth,0);assert_eq!(r.active_realm,None);assert_eq!(r.native_access_caller,None);}
#[test]
fn regexp_symbol_search_descriptors_native_utf16_and_string_dispatch(){
 let mut r=runtime();r.execute(r#"
var search=RegExp.prototype[Symbol.search],desc=Object.getOwnPropertyDescriptor(RegExp.prototype,Symbol.search);
if(typeof search!=='function'||search.name!=='[Symbol.search]'||search.length!==1||!desc.writable||desc.enumerable||!desc.configurable)throw 'intrinsic descriptor';
var re=/a/dg;re.lastIndex=17;if(search.call(re,'😀\ud800a')!==3||re.lastIndex!==17)throw 'raw native position and restore';
if('ba'.search(re)!==1||re.lastIndex!==17)throw 'string dispatch';
if('b'.search(re)!==-1||re.lastIndex!==17)throw 'native failure restore';
re=/a/y;re.lastIndex=1;if(search.call(re,'ba')!==-1||re.lastIndex!==1)throw 'sticky starts zero';
var seen=0;re.exec=function(s){seen++;return {index:'custom'}};if('x'.search(re)!=='custom'||seen!==1||re.lastIndex!==1)throw 'actual override';
"#,&mut NoHost).unwrap();clean(&r);
}
#[test]
fn regexp_symbol_search_generic_order_proxy_function_and_uncoerced_index(){
 let mut r=runtime();r.execute(r#"
var search=RegExp.prototype[Symbol.search],seen='',last=7,token={};
var result={get index(){seen+='I';if(last!==7)throw 'index before restore';return token}},rx={};
Object.defineProperty(rx,'lastIndex',{get:function(){seen+='L';return last},set:function(v){seen+='S'+v;last=v}});
Object.defineProperty(rx,'exec',{get:function(){seen+='E';return function(s){seen+='C';if(this!==rx||s!=='ab'||last!==0)throw 'actual exec';last=4;return result}}});
var input={toString:function(){seen+='T';return 'ab'}};if(search.call(rx,input)!==token||seen!=='TLS0ECLS7I')throw seen;
function f(){};f.lastIndex=2;f.exec=function(s){if(this!==f||s!=='undefined')throw 'function call';return {index:12}};if(search.call(f)!==12||f.lastIndex!==2)throw 'function receiver';
var trace='',target={lastIndex:5,exec:function(){this.lastIndex=8;return {index:3}}};var p=new Proxy(target,{get:function(t,k,r){trace+='G'+k+';';return Reflect.get(t,k,r)},set:function(t,k,v,r){trace+='S'+k+':'+v+';';return Reflect.set(t,k,v,r)}});
if(search.call(p,'a')!==3||target.lastIndex!==5||trace!=='GlastIndex;SlastIndex:0;Gexec;SlastIndex:8;GlastIndex;SlastIndex:5;')throw trace;
"#,&mut NoHost).unwrap();clean(&r);
}
#[test]
fn regexp_symbol_search_same_value_nan_signed_zero_and_object_identity(){
 let mut r=runtime();r.execute(r#"
var search=RegExp.prototype[Symbol.search];
for(var previous of [0,-0,NaN,undefined,'0',{},2n]){var last=previous,sets=[],rx={exec:function(){last=previous;return null}};Object.defineProperty(rx,'lastIndex',{get:function(){return last},set:function(v){sets.push(v);last=v}});if(search.call(rx,'x')!==-1||!Object.is(last,previous)||sets.length!==(Object.is(previous,0)?0:1))throw 'SameValue unchanged';
rx.exec=function(){last=8;return {index:0}};sets=[];if(search.call(rx,'x')!==0||!Object.is(last,previous)||sets.length!==(Object.is(previous,0)?1:2))throw 'SameValue restore';}
"#,&mut NoHost).unwrap();clean(&r);
}
#[test]
fn regexp_symbol_search_abrupt_paths_do_not_speculatively_restore(){
 let mut r=runtime();r.execute(r#"
var search=RegExp.prototype[Symbol.search],marker={},reads=0,rx={lastIndex:5,exec:function(){this.lastIndex=9;throw marker}};
try{search.call(rx,'a');throw 'missing exec throw'}catch(e){if(e!==marker)throw e}if(rx.lastIndex!==9)throw 'exec abrupt restored';
rx={get lastIndex(){reads++;return 0},exec:function(){return 7}};var caught=false;try{search.call(rx,'a')}catch(e){caught=e instanceof TypeError}if(!caught||reads!==1)throw 'invalid result before second Get';
rx={lastIndex:5,exec:function(){throw 'must not execute'}};Object.defineProperty(rx,'lastIndex',{writable:false});caught=false;try{search.call(rx,'a')}catch(e){caught=e instanceof TypeError}if(!caught)throw 'strict reset';
var last=5,calls=0;rx={exec:function(){calls++;last=9;return {get index(){throw 'must not Get index'}}}};Object.defineProperty(rx,'lastIndex',{get:function(){return last},set:function(v){if(v===5)throw marker;last=v}});try{search.call(rx,'a');throw 'missing restore throw'}catch(e){if(e!==marker)throw e}if(calls!==1||last!==9)throw 'restore abrupt';
reads=0;rx={get lastIndex(){reads++;throw 'must not Get lastIndex'}};try{search.call(rx,{toString:function(){throw marker}});throw 'missing conversion throw'}catch(e){if(e!==marker)throw e}if(reads)throw 'conversion order';
var converted=0;for(var value of [null,undefined,1,'x',true,Symbol()]){caught=false;try{search.call(value,{toString:function(){converted++;return 'a'}})}catch(e){caught=e instanceof TypeError}if(!caught||converted)throw 'initial receiver check';}
"#,&mut NoHost).unwrap();clean(&r);
}
#[test]
fn regexp_symbol_search_noncallable_exec_fallback_and_abrupt_index(){
 let mut r=runtime();r.execute(r#"
var search=RegExp.prototype[Symbol.search],re=/a/g;re.exec=17;re.lastIndex=6;if(search.call(re,'ba')!==1||re.lastIndex!==6)throw 'internal matcher fallback';
var rx={lastIndex:6,exec:17},caught=false;try{search.call(rx,'a')}catch(e){caught=e instanceof TypeError}if(!caught||rx.lastIndex!==0)throw 'impostor reset then fallback';
var marker={};rx={lastIndex:5,exec:function(){this.lastIndex=9;return {get index(){if(rx.lastIndex!==5)throw 'late restore';throw marker}}}};try{search.call(rx,'a');throw 'missing index throw'}catch(e){if(e!==marker)throw e}if(rx.lastIndex!==5)throw 'index after restore';
rx={lastIndex:0,exec:function(){return function(){}}};if(search.call(rx,'a')!==undefined)throw 'function result is object';
"#,&mut NoHost).unwrap();clean(&r);
}
#[test]
fn regexp_symbol_search_actual_callee_error_realm_and_caller_recovery(){
 let mut r=runtime();let realm=r.allocate_intrinsic_realm().unwrap();for name in ["RegExp","TypeError"]{let value=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,name)).unwrap();r.define_global(&format!("Child{name}"),value).unwrap();}
 r.execute("var child=ChildRegExp.prototype[Symbol.search],caught;try{child.call(null,'a')}catch(e){caught=e}if(!(caught instanceof ChildTypeError)||caught instanceof TypeError)throw 'child receiver error';caught=undefined;try{child.call({lastIndex:0,exec:function(){return 1}},'a')}catch(e){caught=e}if(!(caught instanceof ChildTypeError))throw 'child exec result error';if('ba'.search(/a/)!==1)throw 'caller recovery';",&mut NoHost).unwrap();clean(&r);
}
struct Native{allowed:bool}
impl Host for Native{
 fn owns_property(&self,_:u32,_:&str)->bool{false}
 fn native_access_owner(&self,_:u32)->Option<u32>{Some(77)}
 fn validate_window_access(&self,_:Option<u32>,owner:u32)->Result<(),String>{assert_eq!(owner,77);if self.allowed{Ok(())}else{Err("search Window access denied".into())}}
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("ordinary Window Get must stay in VM")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("ordinary Window Set must stay in VM")}
 fn call(&mut self,id:u32,name:&str,_:&[Value])->Result<Value,String>{assert_eq!((id,name),(1234,"revoke"));self.allowed=false;Ok(Value::Undefined)}
}
#[test]
fn regexp_symbol_search_window_revalidates_each_observable_boundary(){
 for stage in ["conversion","previous","execGet","execCall","current"]{
 let mut r=runtime();r.define_global("native",Value::Host(1234)).unwrap();r.bind_browser_global(1234).unwrap();r.define_host_function("revoke",1234,"revoke").unwrap();let mut h=Native{allowed:true};
 r.execute(&format!(r#"var stage='{stage}',last=7,seen='',gets=0,revoking=true,input={{toString:function(){{seen+='T';if(revoking&&stage==='conversion')revoke();return 'a'}}}};
 Object.defineProperty(native,'lastIndex',{{configurable:true,get:function(){{seen+='L';gets++;if(revoking&&(stage==='previous'&&gets===1||stage==='current'&&gets===2))revoke();return last}},set:function(v){{seen+='S';last=v}}}});
 Object.defineProperty(native,'exec',{{configurable:true,get:function(){{seen+='E';if(revoking&&stage==='execGet')revoke();return function(){{seen+='C';last=9;if(revoking&&stage==='execCall')revoke();return {{index:4}}}}}}}});"#),&mut h).unwrap();let input=r.binding_value(r.global_environment,"input").unwrap();r.begin_job();let error=r.regexp_symbol_search(Value::Host(1234),&[input],&mut h).unwrap_err();assert!(error.exception.is_none()&&error.message.contains("search Window access denied"),"{stage}: {}",error.message);clean(&r);h.allowed=true;r.begin_job();
 let expected=match stage{"conversion"=>"T","previous"=>"TL","execGet"=>"TLSE","execCall"=>"TLSEC",_=>"TLSECL"};r.execute(&format!("if(seen!=='{expected}')throw seen;revoking=false;last=7;seen='';gets=0;"),&mut h).unwrap();let input=r.binding_value(r.global_environment,"input").unwrap();assert!(matches!(r.regexp_symbol_search(Value::Host(1234),&[input],&mut h).unwrap(),Value::Number(n) if n==4.0));r.execute("if(last!==7||seen!=='TLSECLS')throw 'fresh Window recovery';",&mut h).unwrap();clean(&r);
 }
}
#[test]
fn regexp_symbol_search_owned_snapshot_refusal_refunds_and_recovers(){
 let mut r=runtime();let rx=r.execute("var gets=0,calls=0,rx={get lastIndex(){gets++;return 0},exec:function(){calls++;return null}};rx;",&mut NoHost).unwrap();r.begin_job();let baseline=r.value_bytes;let limit=r.limits.heap.retained_values;r.limits.heap.retained_values=baseline+8191;
 for _ in 0..16{r.begin_job();let error=r.regexp_symbol_search(rx.clone(),&[Value::String("a".repeat(8192))],&mut NoHost).unwrap_err();assert!(error.exception.is_none()&&error.message.contains("RegExp input workspace limit"),"{}",error.message);assert_eq!(r.value_bytes,baseline);clean(&r);}
 r.limits.heap.retained_values=limit;r.begin_job();r.execute("if(gets||calls)throw 'refused snapshot executed Get';if(RegExp.prototype[Symbol.search].call(rx,'a')!==-1||calls!==1||gets!==2)throw 'snapshot recovery';",&mut NoHost).unwrap();clean(&r);
}
#[test]
fn regexp_symbol_search_native_paths_keep_zero_result_object_headroom(){
 let mut r=runtime();r.execute("var re=/a/dg,search=RegExp.prototype[Symbol.search],exec=re.exec,gets=0,custom={lastIndex:7,exec:function(){return []}},bound={lastIndex:7,exec:exec.bind(re)},fallback=/a/dg;fallback.exec=17;Object.defineProperty(re,'exec',{get:function(){gets++;return exec}});re.lastIndex=7;fallback.lastIndex=7;search.call(re,'ba');search.call(fallback,'ba');",&mut NoHost).unwrap();let search=r.binding_value(r.global_environment,"search").unwrap();let re=r.binding_value(r.global_environment,"re").unwrap();let fallback=r.binding_value(r.global_environment,"fallback").unwrap();let custom=r.binding_value(r.global_environment,"custom").unwrap();let bound=r.binding_value(r.global_environment,"bound").unwrap();r.begin_job();let baseline=(r.objects.len(),r.properties,r.value_bytes,r.retained_regexp);let limit=r.limits.heap.objects;r.limits.heap.objects=r.objects.len();
 for receiver in [re,fallback]{for _ in 0..16{r.begin_job();assert!(matches!(r.call_value(search.clone(),&[Value::String("ba".into())],receiver.clone(),&mut NoHost).unwrap(),Value::Number(n) if n==1.0));assert_eq!((r.objects.len(),r.properties,r.value_bytes,r.retained_regexp),baseline);let Value::Object(id)=receiver else{panic!("regexp")};assert!(matches!(r.get_property(id,"lastIndex").unwrap(),Value::Number(n) if n==7.0));clean(&r);}}
 for receiver in [custom,bound]{r.begin_job();let Value::Object(id)=r.binding_value(r.global_environment,"re").unwrap()else{panic!("regexp")};r.set_property(id,"lastIndex".into(),Value::Number(0.0)).unwrap();let error=r.call_value(search.clone(),&[Value::String("ba".into())],receiver.clone(),&mut NoHost).unwrap_err();assert!(error.exception.is_none()&&error.message.contains("Object identity limit"),"{}",error.message);if let Value::Object(bound_id)=r.binding_value(r.global_environment,"bound").unwrap(){if matches!(receiver,Value::Object(n) if n==bound_id){assert!(matches!(r.get_property(id,"lastIndex").unwrap(),Value::Number(n) if n==2.0));}}clean(&r);}
 r.limits.heap.objects=limit;r.begin_job();r.execute("if(gets!==17)throw 'native exec Get count';re.lastIndex=7;if(search.call(re,'ba')!==1||re.lastIndex!==7)throw 'native search recovery';",&mut NoHost).unwrap();clean(&r);
}
#[test]
fn regexp_symbol_search_releases_snapshots_before_allocating_index_getter(){
 let mut r=runtime();let rx=r.execute("var saved='p'.repeat(16384),last=saved,published='',result={get index(){published='z'.repeat(49152);return 4}},rx={exec:function(){last=9;return result}};Object.defineProperty(rx,'lastIndex',{get:function(){return last},set:function(v){last=v}});rx;",&mut NoHost).unwrap();r.begin_job();let baseline=r.value_bytes;let limit=r.limits.heap.retained_values;r.limits.heap.retained_values=baseline+57344;
 assert!(matches!(r.regexp_symbol_search(rx,&[Value::String("a".repeat(16384))],&mut NoHost).unwrap(),Value::Number(n) if n==4.0));clean(&r);r.limits.heap.retained_values=limit;r.begin_job();r.execute("if(last!==saved||published.length!==49152||published[49151]!=='z')throw 'preserve author publication';if('ba'.search(/a/)!==1)throw 'early release recovery';",&mut NoHost).unwrap();clean(&r);
}
#[test]
fn regexp_symbol_search_restoration_revalidates_distinct_native_result(){
 let mut r=runtime();r.define_global("native",Value::Host(1234)).unwrap();r.bind_browser_global(1234).unwrap();r.define_host_function("revoke",1234,"revoke").unwrap();let mut h=Native{allowed:true};let rx=r.execute("var indexGets=0,last=7,revoking=true,rx={exec:function(){last=9;return native}};Object.defineProperty(native,'index',{configurable:true,get:function(){indexGets++;return 4}});Object.defineProperty(rx,'lastIndex',{get:function(){return last},set:function(v){last=v;if(v===7&&revoking)revoke()}});rx;",&mut h).unwrap();r.begin_job();let error=r.regexp_symbol_search(rx.clone(),&[Value::String("a".into())],&mut h).unwrap_err();assert!(error.exception.is_none()&&error.message.contains("search Window access denied"));clean(&r);h.allowed=true;r.begin_job();r.execute("if(last!==7||indexGets)throw 'restored before denied index';revoking=false;",&mut h).unwrap();assert!(matches!(r.regexp_symbol_search(rx,&[Value::String("a".into())],&mut h).unwrap(),Value::Number(n) if n==4.0));r.execute("if(last!==7||indexGets!==1)throw 'distinct result recovery';",&mut h).unwrap();clean(&r);
}
#[test]
fn regexp_symbol_search_plain_data_restore_transfers_saved_backing(){
 for receiver in ["{}", "function(){}"] {
 let mut r=runtime();let rx=r.execute(&format!("var payload='q'.repeat(32768),published='',result={{index:4}},rx={receiver};rx.lastIndex='p'.repeat(32768);rx.exec=function(){{published=payload;return result}};rx.exec();published='';rx;"),&mut NoHost).unwrap();r.begin_job();let baseline=r.value_bytes;let limit=r.limits.heap.retained_values;r.limits.heap.retained_values=baseline+40960;
 assert!(matches!(r.regexp_symbol_search(rx,&[Value::String("a".into())],&mut NoHost).unwrap(),Value::Number(n) if n==4.0));assert_eq!(r.value_bytes,baseline+32768);clean(&r);r.limits.heap.retained_values=limit;r.begin_job();r.execute("if(rx.lastIndex.length!==32768||rx.lastIndex[0]!=='p'||published!==payload)throw 'ordinary restoration transfer';if('ba'.search(/a/)!==1)throw 'data transfer recovery';",&mut NoHost).unwrap();clean(&r);
 }
}
#[test]
fn regexp_symbol_search_deferred_first_reflect_observation_and_foreign_descriptor(){
 let mut r=runtime();let owner=r.regexp_prototype.unwrap();let key=r.symbol_search.unwrap();assert!(matches!(r.objects[owner].symbol_properties[&key].value,StoredValue::DeferredNative(_)));let functions=r.function_arena.occupied;
 let method=r.reflect_get_symbol(Ordinary::Object(owner),key,&Value::Null,&mut NoHost).unwrap();assert_eq!(r.function_arena.occupied,functions+1);assert!(matches!(r.objects[owner].symbol_properties[&key].value,StoredValue::Value(Value::Function(_))));r.define_global("observedSearch",method).unwrap();r.execute("if(Object.getOwnPropertyDescriptor(RegExp.prototype,Symbol.search).value!==observedSearch||Reflect.get(RegExp.prototype,Symbol.search,{})!==observedSearch||new Proxy(RegExp.prototype,{})[Symbol.search]!==observedSearch)throw 'one search identity';",&mut NoHost).unwrap();clean(&r);
 let realm=r.allocate_intrinsic_realm().unwrap();for name in ["RegExp","TypeError"]{let value=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,name)).unwrap();r.define_global(&format!("Child{name}"),value).unwrap();}
 r.execute("var search=Object.getOwnPropertyDescriptor(ChildRegExp.prototype,Symbol.search).value,caught;try{search.call(null,'a')}catch(e){caught=e}if(!(caught instanceof ChildTypeError)||caught instanceof TypeError)throw 'first descriptor defining realm';",&mut NoHost).unwrap();clean(&r);
}
#[test]
fn regexp_symbol_search_pending_inventory_flags_replace_delete_and_frozen_invariants(){
 for mode in ["flags","replace","delete"]{let mut r=runtime();r.execute("var p=RegExp.prototype,k=Symbol.search;function wrong(){};var liar=new Proxy(p,{get:function(){return wrong},set:function(){return true}});Reflect.ownKeys;Reflect.has;Reflect.defineProperty;Reflect.deleteProperty;Reflect.set;Object.freeze;Array.prototype.includes;",&mut NoHost).unwrap();let owner=r.regexp_prototype.unwrap();let key=r.symbol_search.unwrap();let limit=r.limits.capacity.functions;let functions=r.function_arena.occupied;r.limits.capacity.functions=functions;r.begin_job();
 r.execute("if(!Reflect.ownKeys(p).includes(k)||!Reflect.has(p,k))throw 'pending key inventory';",&mut NoHost).unwrap();
 match mode{
 "flags"=>{r.execute("Object.freeze(p);if(Reflect.defineProperty(p,k,{value:wrong}))throw 'frozen pending redefine';var caught=false;try{liar[k]}catch(e){caught=e instanceof TypeError}if(!caught)throw 'frozen get lie';caught=false;try{Reflect.set(liar,k,wrong)}catch(e){caught=e instanceof TypeError}if(!caught)throw 'frozen set lie';",&mut NoHost).unwrap();assert!(matches!(r.objects[owner].symbol_properties[&key].value,StoredValue::DeferredNative(_)));},
 "replace"=>r.execute("p[k]=wrong;if(p[k]!==wrong)throw 'pending overwrite';",&mut NoHost).map(|_|()).unwrap(),
 _=>{r.execute("if(!Reflect.deleteProperty(p,k)||Reflect.has(p,k))throw 'pending deletion';",&mut NoHost).unwrap();}
 }
 assert_eq!(r.function_arena.occupied,functions);clean(&r);r.limits.capacity.functions=limit;r.begin_job();if mode=="flags"{r.execute("var actual=p[k];if(typeof actual!=='function'||new Proxy(p,{get:function(){return actual}})[k]!==actual||!Reflect.set(new Proxy(p,{set:function(){return true}}),k,actual))throw 'frozen actual identity';",&mut NoHost).unwrap();clean(&r);}
 }
}
