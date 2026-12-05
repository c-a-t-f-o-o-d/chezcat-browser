//! Original snapshot ordering, identity and bounded refusal witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self,_:u32,_:&str)->Result<Value,String>{Err("No native reads".into())}
    fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{Err("No native writes".into())}
    fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{Err("No native calls".into())}
}
fn succeeds(s:&str){Runtime::for_test().execute(s,&mut NoHost).unwrap();}

#[test]
fn set_difference_metadata_brands_and_intrinsic_result(){succeeds(r#"
var f=Set.prototype.difference,d=Object.getOwnPropertyDescriptor(Set.prototype,'difference');
if(f.name!=='difference'||f.length!==1||!d.writable||d.enumerable||!d.configurable||Object.hasOwn(f,'prototype'))throw 'metadata';
var caught;try{new f();}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'constructible';
var reads=0,other={get size(){reads++;throw 'read';}};
for(var receiver of [null,undefined,{},Set.prototype,new Map(),new WeakSet(),new Proxy({},{})]){caught=undefined;try{f.call(receiver,other);}catch(e){caught=e;}if(!(caught instanceof TypeError)||reads)throw 'brand before reads';}
var s=new Set([1]),out=s.difference(new Set());if(out===s||Object.getPrototypeOf(out)!==Set.prototype||!out.has(1)||s.size!==1)throw 'intrinsic';
"#);}

#[test]
fn set_difference_independent_all_four_element_pair_oracle(){
    let mut r=Runtime::for_test();
    for left in 0u32..16 {for right in 0u32..16 {
        let a:Vec<i32>=(0..4).rev().filter(|n|left&(1<<n)!=0).map(|n|n-2).collect();
        let b:Vec<i32>=(0..4).filter(|n|right&(1<<n)!=0).map(|n|n-2).collect();
        let expected:Vec<i32>=a.iter().copied().filter(|v|!b.contains(v)).collect();
        let list=|v:&[i32]|v.iter().map(i32::to_string).collect::<Vec<_>>().join(",");
        let source=format!("var left=new Set([{}]),right=new Set([{}]);if(Array.from(left.difference(right)).join(',')!=='{}'||Array.from(left).join(',')!=='{}'||Array.from(right).join(',')!=='{}')throw 'finite difference oracle';",list(&a),list(&b),list(&expected),list(&a),list(&b));
        r.execute(&source,&mut NoHost).unwrap_or_else(|e|panic!("left{left}/right{right}: {e}"));
    }}
}

#[test]
fn set_difference_record_order_branches_cached_has_and_validation(){succeeds(r#"
var log='',calls=0,keyCalls=0,other={get size(){log+='s';return {valueOf:function(){log+='x';return 2.9;}};},get has(){log+='h';return function(k){'use strict';if(this!==other||arguments.length!==1)throw 'has arguments';calls++;Object.defineProperty(other,'has',{value:function(){throw 'replacement';},configurable:true});return k===2?{}:0;};},get keys(){log+='k';return function(){keyCalls++;throw 'unused';};}};
if(Array.from(new Set([1,2]).difference(other)).join(',')!=='1'||log!=='sxhk'||calls!==2||keyCalls)throw 'equal branch';
for(var bad of [NaN,undefined,'no',-1,-Infinity,BigInt(1),Symbol()]){var reads=0,o={size:bad,get has(){reads++;throw 'late';}};var caught=undefined;try{new Set().difference(o);}catch(e){caught=e;}if(!(caught instanceof Error)||reads)throw 'size validation';}
for(var size of [0,Infinity,-0.5]){var empty={size:size,has:function(){throw 'empty has';},keys:function(){throw 'empty keys';}};if(new Set().difference(empty).size)throw 'empty branch';}
var effects='',badHas={get size(){effects+='s';return 0;},get has(){effects+='h';return 1;},get keys(){effects+='k';throw 'late';}};caught=undefined;try{new Set().difference(badHas);}catch(e){caught=e;}if(!(caught instanceof TypeError)||effects!=='sh')throw 'has validation';
for(var primitive of [null,undefined,1,'x',true]){caught=undefined;try{new Set().difference(primitive);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'primitive other';}
for(var keys of [null,undefined,1,{}]){caught=undefined;try{new Set().difference({size:0,has:function(){},keys:keys});}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'keys validation';}
"#);}

#[test]
fn set_difference_has_visits_snapshot_despite_original_clear_delete_reinsert(){succeeds(r#"
var receiver=new Set([1,2,3]),seen=[],other={size:Infinity,has:function(k){seen.push(k);if(k===1){receiver.clear();receiver.add(9);receiver.add(1);if(Array.from(new Set([7,8]).difference(new Set([8]))).join(',')!=='7')throw 'nested';}return k===2;},keys:function(){throw 'unused';}};
if(Array.from(receiver.difference(other)).join(',')!=='1,3'||seen.join(',')!=='1,2,3'||Array.from(receiver).join(',')!=='9,1')throw 'snapshot';
var r=new Set([1]),o={size:1,get has(){r.add(2);return function(){throw 'size after getter';};},keys:function(){return [2][Symbol.iterator]();}};if(Array.from(r.difference(o)).join(',')!=='1')throw 'record precedes snapshot/branch';
"#);}

#[test]
fn set_difference_snapshot_precedes_keys_call_and_cached_next_getter(){succeeds(r#"
var receiver=new Set([1,2,3]),reads=0,index=0,it={get next(){reads++;receiver.delete(2);receiver.add(8);return function(){Object.defineProperty(it,'next',{value:function(){throw 'replacement';},configurable:true});index++;if(index<=2)return {value:3,done:false};if(index===3){receiver.clear();return {value:9,done:false};}return {done:true};};}},other={size:0,has:function(){throw 'unused';},keys:function(){if(this!==other||arguments.length)throw 'keys arguments';receiver.delete(1);receiver.add(9);return it;}};
if(Array.from(receiver.difference(other)).join(',')!=='1,2'||reads!==1||receiver.size)throw 'copy before acquisition/cached next';
"#);}

#[test]
fn set_difference_exact_identity_nan_zero_symbols_raw_keys_and_receiver_order(){succeeds(r#"
var a={toString:function(){throw 'coercion';},[Symbol.toPrimitive]:function(){throw 'coercion';}},b={},f=function(){},s=Symbol('s'),t=Symbol('s');
var values=[a,b,f,s,t,NaN,-0,'\ud800','\ufffd','😀'],left=new Set(values),remove=new Set([b,t,NaN,'\ufffd','\ud83d\ude00']);var out=Array.from(left.difference(remove));if(out.length!==5||out[0]!==a||out[1]!==f||out[2]!==s||1/out[3]!==Infinity||out[4]!=='\ud800')throw 'identity';
var small={size:Infinity,has:function(k){return k===a||k===s||k!==k;},keys:function(){throw 'unused';}};var keep=Array.from(new Set([a,s,NaN,-0,'\ud800']).difference(small));if(keep.length!==2||1/keep[0]!==Infinity||keep[1]!=='\ud800')throw 'has identity';
"#);}

#[test]
fn set_difference_intrinsic_result_ignores_author_constructor_and_methods(){succeeds(r#"
var C=Set,method=Set.prototype.difference,left=new Set([1,2]),calls=0,originals={},other={size:0,has:function(){throw 'unused';},keys:function(){return [2][Symbol.iterator]();}};
Object.defineProperty(left,'constructor',{get:function(){calls++;throw 'constructor';}});Object.defineProperty(Set,Symbol.species,{get:function(){calls++;throw 'species';},configurable:true});
for(var name of ['add','has','delete']){originals[name]=Set.prototype[name];Object.defineProperty(Set.prototype,name,{get:function(){calls++;throw 'method';},configurable:true});}Set=function(){throw 'global constructor';};var out=method.call(left,other);Set=C;
for(var name of ['add','has','delete'])Object.defineProperty(Set.prototype,name,{value:originals[name],writable:true,configurable:true});delete Set[Symbol.species];if(calls||Object.getPrototypeOf(out)!==Set.prototype||Array.from(out).join(',')!=='1')throw 'intrinsic';
"#);}

#[test]
fn set_difference_abrupt_callbacks_and_iterator_steps_preserve_prior_effects_without_close(){succeeds(r#"
var marker={},published,caught,closed=0,left=new Set([1]),small={size:Infinity,has:function(k){published={kept:k};left.add(2);throw marker;},keys:function(){throw 'unused';}};
try{left.difference(small);}catch(e){caught=e;}if(caught!==marker||published.kept!==1||!left.has(2))throw 'has effects';
for(var stage of ['call','nextGetter','next','done','value']){var it={get next(){if(stage==='nextGetter')throw marker;return function(){published={kept:stage};if(stage==='next')throw marker;return {get done(){if(stage==='done')throw marker;return false;},get value(){throw marker;}};};},return:function(){closed++;throw 'no close';}},other={size:0,has:function(){throw 'unused';},keys:function(){if(stage==='call')throw marker;return it;}};caught=undefined;try{new Set([1]).difference(other);}catch(e){caught=e;}if(caught!==marker||closed)throw 'iterator abrupt';}
if(Array.from(new Set([3,4]).difference(new Set([4]))).join(',')!=='3')throw 'fresh recovery';
"#);}

#[test]
fn set_difference_entry_guard_copy_precedes_keys_and_preserves_record_effects(){
    let mut r=Runtime::for_test();r.execute("var dr=new Set([1,2]),dCalls=0,dPublished;var dout={get size(){dPublished={kept:7};return 0;},has:function(){throw 'unused';},keys:function(){dCalls++;return [][Symbol.iterator]();}};dr.difference(dout);dCalls=0;",&mut NoHost).unwrap();
    let cap=r.limits.test_collection_entries;r.limits.test_collection_entries=Some((1,16384));let error=r.execute("dr.difference(dout);",&mut NoHost).unwrap_err();assert!(error.contains("Collection entry limit"),"{error}");assert!(r.transient_registration_is_empty());r.limits.test_collection_entries=cap;
    r.execute("if(dCalls!==0||dPublished.kept!==7||dr.size!==2)throw 'copy refusal ordering';if(Array.from(dr.difference(new Set([2]))).join(',')!=='1')throw 'fresh';",&mut NoHost).unwrap();
}

#[test]
fn set_difference_work_step_deadline_retained_refusals_recover(){
    for mode in 0..4{
        let mut r=Runtime::for_test();r.execute("var dr=new Set([1]),dout=new Set([1]);dr.difference(dout);0;",&mut NoHost).unwrap();let Value::Object(id)=r.binding_value(r.global_environment,"dr").unwrap() else{panic!("receiver")};let other=r.binding_value(r.global_environment,"dout").unwrap();let retained=r.limits.heap.retained_values;r.begin_job();
        if mode==0{r.copy_bytes=0;}else if mode==1{r.steps=0;}else if mode==2{r.steps=256;r.job_deadline=std::time::Instant::now();}else{r.limits.heap.retained_values=r.value_bytes;}
        let error=r.set_difference(id,&other,&mut NoHost).unwrap_err();assert!(error.exception.is_none(),"{}",error.message);assert_eq!(r.collection(id,Kind::Set).unwrap().ordered.len(),1);assert!(r.transient_registration_is_empty());
        r.limits.heap.retained_values=retained;r.begin_job();let Value::Object(out)=r.set_difference(id,&other,&mut NoHost).unwrap() else{panic!("result")};assert_eq!(r.collection(out,Kind::Set).unwrap().ordered.len(),0);
    }
}
