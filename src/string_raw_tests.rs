//! Original raw String producer witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{Err("No native reads".into())}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{Err("No native writes".into())}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{Err("No native calls".into())}
}
fn succeeds(s:&str){Runtime::for_test().execute(s,&mut NoHost).unwrap();}
#[test]
fn string_raw_metadata_receivers_empty_and_primitive_raw(){succeeds(r#"
var f=String.raw,d=Object.getOwnPropertyDescriptor(String,'raw');Object.defineProperty(Number.prototype,'raw',{get:function(){'use strict';if(typeof this!=='object'||this.valueOf()!==7)throw 'boxed template';return ['N'];},configurable:true});if(f(7)!=='N')throw 'primitive template';delete Number.prototype.raw;if(f.name!=='raw'||f.length!==1||!d.writable||d.enumerable||!d.configurable||Object.hasOwn(f,'prototype'))throw 'metadata';if(f.call(null,{raw:['A','B']},'x')!=='AxB'||f({raw:'abc'},1,2)!=='a1b2c'||f({raw:123})!==''||f({raw:{length:0}},Symbol())!=='')throw 'generic and empty';for(var v of [null,undefined]){var caught;try{f(v);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'template ToObject';var caught;try{f({raw:v});}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'raw ToObject';}var caught;try{new f({raw:[]});}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'nonconstructor';
"#);}
#[test]
fn string_raw_exact_segments_substitutions_and_missing_values(){succeeds(r#"
if(String.raw({raw:['\ud800','\udc00']})!=='\ud800\udc00'||String.raw({raw:['\ud800','']},'\udc00')!=='\ud800\udc00')throw 'pair composition';if(String.raw({raw:['A','B','C']},1)!=='A1BC'||String.raw({raw:{length:3,0:'A',2:'C'}},null,undefined)!=='AnullundefinedundefinedC')throw 'missing segments/substitutions';for(var s of ['\u0000','\u007f','\ud7ff','\ud800','\udfff','\ue000','\uffff','😀'])if(String.raw({raw:[s,s]},s)!==s+s+s)throw 'exact units';if(String.raw({raw:['x']},{toString:function(){throw 'unused';}})!=='x')throw 'unused substitution';
"#);}
#[test]
fn string_raw_getter_order_length_capture_and_reentrancy(){succeeds(r#"
var f=String.raw,log='',raw={get length(){log+='L';return {valueOf:function(){log+='N';return 2;}};},get 0(){log+='0';return {toString:function(){log+='A';return 'a';}};},get 1(){log+='1';return {toString:function(){log+='B';return 'b';}};}},template={get raw(){log+='R';return raw;}},sub={toString:function(){log+='S';raw.length=0;String.raw=function(){return 'changed';};if(f({raw:['x','y']},'!')!=='x!y')throw 'nested';return 's';}};if(f(template,sub)!=='asb'||log!=='RLN0AS1B'||String.raw()!=='changed')throw 'ordered live traversal';String.raw=f;
"#);}
#[test]
fn string_raw_proxy_access_and_abrupt_identity_preserve_effects(){succeeds(r#"
var f=String.raw,log='',marker=new TypeError('author'),raw=new Proxy({length:2,0:'A',1:'B'},{get:function(t,k,r){log+=k+';';return Reflect.get(t,k,r);}});if(f({raw:raw},'x')!=='AxB'||log!=='length;0;1;')throw 'proxy get';log='';var caught;try{f({get raw(){log+='R';return {get length(){log+='L';return 2;},get 0(){log+='0';return 'a';},get 1(){log+='1';throw 'later';}};}},{toString:function(){log+='S';throw marker;}});}catch(e){caught=e;}if(caught!==marker||log!=='RL0S')throw 'abrupt identity/order';for(var n of [-1,-Infinity,NaN,undefined])if(f({raw:{length:n,get 0(){throw 'unused';}}},Symbol())!=='')throw 'zero ToLength';var caught;try{f({raw:{length:Symbol()}});}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'length TypeError';var caught;try{f({raw:[Symbol()]});}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'segment TypeError';
"#);}
#[test]
fn string_raw_later_getter_and_conversion_observe_prior_effects(){succeeds(r#"
var log='',raw={length:3,0:'A',get 1(){log+='1';return this.changed;},get 2(){log+='2';return 'C';}},sub={toString:function(){log+='S';raw.changed='B';return 'x';}};if(String.raw({raw:raw},sub)!=='AxBC'||log!=='S12')throw 'live later getter';var caught;try{String.raw({raw:['a','b']},Symbol());}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'substitution TypeError';
"#);}
#[test]
fn string_raw_staging_workspace_refund_resource_refusal_and_recovery(){
for mode in 0..5{let mut r=Runtime::for_test();r.execute("var rawFixture={raw:['A\\ud800','\\udc00B']};",&mut NoHost).unwrap();let fixture=r.binding_value(r.global_environment,"rawFixture").unwrap();let before=r.value_bytes;let cap=r.limits.heap.retained_values;let string_cap=r.limits.capacity.string_bytes;r.begin_job();if mode==0{r.copy_bytes=0;}else if mode==1{r.steps=0;}else if mode==2{r.steps=256;r.job_deadline=Instant::now();}else if mode==3{r.limits.heap.retained_values=before+3;}else{r.limits.capacity.string_bytes=3;}let error=r.string_raw_value(&[fixture.clone()],&mut NoHost).unwrap_err();let e=&error.message;assert!(error.exception.is_none()&&(e.contains("work")||e.contains("step")||e.contains("time")||e.contains("workspace")||e.contains("String limit")),"{e}");assert_eq!(r.value_bytes,before);assert!(r.transient_registration_is_empty());r.limits.heap.retained_values=cap;r.limits.capacity.string_bytes=string_cap;r.begin_job();let value=r.string_raw_value(&[fixture],&mut NoHost).unwrap();let units:Vec<u16>=match value{Value::String(s)=>s.encode_utf16().collect(),Value::StringUnits(u)=>u,_=>panic!("String required")};assert_eq!(units,vec![65,0xd800,0xdc00,66]);assert_eq!(r.value_bytes,before);}
}
