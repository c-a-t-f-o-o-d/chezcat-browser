//! Original size-branch, live mutation and intersection refusal witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self,_:u32,_:&str)->Result<Value,String>{Err("No native reads".into())}
    fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{Err("No native writes".into())}
    fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{Err("No native calls".into())}
}
fn succeeds(s:&str){Runtime::for_test().execute(s,&mut NoHost).unwrap();}

#[test]
fn set_intersection_metadata_brands_and_intrinsic_empty_result(){succeeds(r#"
var f=Set.prototype.intersection,d=Object.getOwnPropertyDescriptor(Set.prototype,'intersection');
if(f.name!=='intersection'||f.length!==1||!d.writable||d.enumerable||!d.configurable||Object.hasOwn(f,'prototype'))throw 'metadata';
var caught;try{new f();}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'constructible';
var reads=0,other={get size(){reads++;throw 'read';}};
for(var receiver of [null,undefined,{},Set.prototype,new Map(),new WeakSet(),new Proxy({},{})]){caught=undefined;try{f.call(receiver,other);}catch(e){caught=e;}if(!(caught instanceof TypeError)||reads)throw 'brand before reads';}
var s=new Set(),out=s.intersection(new Set());if(out===s||Object.getPrototypeOf(out)!==Set.prototype||out.size)throw 'empty intrinsic';
"#);}

#[test]
fn set_intersection_independent_all_four_element_pair_oracle(){
    let mut r=Runtime::for_test();
    for left in 0u32..16 {for right in 0u32..16 {
        let a:Vec<i32>=(0..4).rev().filter(|n|left&(1<<n)!=0).map(|n|n-2).collect();
        let b:Vec<i32>=(0..4).filter(|n|right&(1<<n)!=0).map(|n|n-2).collect();
        let expected:Vec<i32>=if a.len()<=b.len(){a.iter().copied().filter(|v|b.contains(v)).collect()}else{b.iter().copied().filter(|v|a.contains(v)).collect()};
        let list=|v:&[i32]|v.iter().map(i32::to_string).collect::<Vec<_>>().join(",");
        let source=format!("var left=new Set([{}]),right=new Set([{}]);if(Array.from(left.intersection(right)).join(',')!=='{}'||Array.from(left).join(',')!=='{}'||Array.from(right).join(',')!=='{}')throw 'finite intersection oracle';",list(&a),list(&b),list(&expected),list(&a),list(&b));
        r.execute(&source,&mut NoHost).unwrap_or_else(|e|panic!("left{left}/right{right}: {e}"));
    }}
}

#[test]
fn set_intersection_ordered_record_size_branches_cached_has_and_exact_calls(){succeeds(r#"
var log='',calls=0,keyCalls=0,other={get size(){log+='s';return {valueOf:function(){log+='x';return 2.9;}};},get has(){log+='h';return function(k){'use strict';if(this!==other||arguments.length!==1)throw 'has arguments';calls++;Object.defineProperty(other,'has',{value:function(){throw 'replaced has';},configurable:true});return k===2?{}:false;};},get keys(){log+='k';return function(){keyCalls++;throw 'unused keys';};}};
if(Array.from(new Set([1,2]).intersection(other)).join(',')!=='2'||log!=='sxhk'||calls!==2||keyCalls)throw 'equal size branch/cached has';
var hasCalls=0,big={size:0,has:function(){hasCalls++;throw 'unused has';},keys:function(){return [1,1,2][Symbol.iterator]();}};
if(Array.from(new Set([3,2,1]).intersection(big)).join(',')!=='1,2'||hasCalls)throw 'keys branch';
for(var size of [0,Infinity,-0.5]){var empty={size:size,has:function(){throw 'empty has';},keys:function(){throw 'empty keys';}};if(new Set().intersection(empty).size)throw 'empty size branch';}
var receiver=new Set([1]),branch={size:1,get has(){receiver.add(2);return function(){throw 'size after getter';};},keys:function(){return [2][Symbol.iterator]();}};
if(Array.from(receiver.intersection(branch)).join(',')!=='2')throw 'current receiver size after record getters';
"#);}

#[test]
fn set_intersection_has_branch_live_delete_reinsert_clear_append_and_nested_calls(){succeeds(r#"
var receiver=new Set([1,2,3]),visited=[],once=false,other={size:Infinity,has:function(k){visited.push(k);if(k===1&&!once){once=true;receiver.delete(2);receiver.delete(1);receiver.add(1);receiver.add(4);if(!new Set([9]).intersection(new Set([9])).has(9))throw 'nested';}return true;},keys:function(){throw 'unused';}};
if(Array.from(receiver.intersection(other)).join(',')!=='1,3,4'||visited.join(',')!=='1,3,1,4')throw 'live reinsert/dedup';
var cleared=new Set([5,6]),seen=[],test={size:Infinity,has:function(k){seen.push(k);if(k===5){cleared.clear();cleared.add(7);}return true;},keys:function(){throw 'unused';}};
if(Array.from(cleared.intersection(test)).join(',')!=='5,7'||seen.join(',')!=='5,7')throw 'clear sequence';
"#);}

#[test]
fn set_intersection_keys_branch_cached_next_and_live_receiver_membership(){succeeds(r#"
var receiver=new Set([1,2,3]),index=0,reads=0,it={get next(){reads++;return function(){Object.defineProperty(it,'next',{value:function(){throw 'replacement';},configurable:true});index++;if(index===1){receiver.delete(1);return {value:1,done:false};}if(index===2){receiver.add(4);return {value:4,done:false};}if(index===3)return {value:4,done:false};if(index===4)return {value:2,done:false};return {done:true};};}},other={size:0,has:function(){throw 'unused';},keys:function(){if(this!==other||arguments.length)throw 'keys arguments';return it;}};
if(Array.from(receiver.intersection(other)).join(',')!=='4,2'||reads!==1)throw 'live membership/order/dedup/cache';
"#);}

#[test]
fn set_intersection_identity_nan_zero_symbols_and_exact_raw_keys(){succeeds(r#"
var a={toString:function(){throw 'coercion';},[Symbol.toPrimitive]:function(){throw 'coercion';}},b={},f=function(){},s=Symbol('s'),t=Symbol('s');
var values=[a,f,s,NaN,-0,'\ud800','😀'],left=new Set(values),right=new Set([b,t,'\ufffd',a,f,s,NaN,0,'\ud83d\ude00','\ud800']);
var out=Array.from(left.intersection(right));if(out.length!==7)throw 'unique identity';for(var i=0;i<values.length;i++){if(i===3){if(out[i]===out[i])throw 'NaN';}else if(out[i]!==values[i])throw 'key';}if(1/out[4]!==Infinity)throw 'zero';
var reverse={size:0,has:function(){throw 'unused';},keys:function(){return [s,s,'\ud800',NaN,-0,a][Symbol.iterator]();}},other=Array.from(left.intersection(reverse));if(other.length!==5||other[0]!==s||other[1]!=='\ud800'||other[2]===other[2]||1/other[3]!==Infinity||other[4]!==a)throw 'other order';
"#);}

#[test]
fn set_intersection_intrinsic_result_ignores_constructor_species_add_receiver_has(){succeeds(r#"
var C=Set,add=Set.prototype.add,has=Set.prototype.has,method=Set.prototype.intersection,left=new Set([1,2]),calls=0,other={size:0,has:function(){throw 'unused';},keys:function(){return [2][Symbol.iterator]();}};
Object.defineProperty(left,'constructor',{get:function(){calls++;throw 'constructor';}});Object.defineProperty(Set,Symbol.species,{get:function(){calls++;throw 'species';},configurable:true});
for(var name of ['add','has'])Object.defineProperty(Set.prototype,name,{get:function(){calls++;throw 'method';},configurable:true});Set=function(){throw 'global constructor';};var out=method.call(left,other);Set=C;
Object.defineProperty(Set.prototype,'add',{value:add,writable:true,configurable:true});Object.defineProperty(Set.prototype,'has',{value:has,writable:true,configurable:true});delete Set[Symbol.species];if(calls||Object.getPrototypeOf(out)!==Set.prototype||Array.from(out).join(',')!=='2')throw 'intrinsic';
"#);}

#[test]
fn set_intersection_abrupt_has_and_iterator_paths_no_close_preserve_prior_effects(){succeeds(r#"
var marker={},published,caught,closed=0,left=new Set([1]),small={size:Infinity,has:function(k){published={kept:k};left.add(2);throw marker;},keys:function(){throw 'unused';}};
try{left.intersection(small);}catch(e){caught=e;}if(caught!==marker||published.kept!==1||!left.has(2))throw 'has effects';
for(var stage of ['call','nextGetter','next','done','value']){
 var it={get next(){if(stage==='nextGetter')throw marker;return function(){published={kept:stage};if(stage==='next')throw marker;return {get done(){if(stage==='done')throw marker;return false;},get value(){throw marker;}};};},return:function(){closed++;throw 'not closed';}},other={size:0,has:function(){throw 'unused';},keys:function(){if(stage==='call')throw marker;return it;}};
 caught=undefined;try{new Set([1]).intersection(other);}catch(e){caught=e;}if(caught!==marker||closed)throw 'iterator abrupt/no close';
}
if(!new Set([3]).intersection(new Set([3])).has(3))throw 'fresh recovery';
"#);}

#[test]
fn set_intersection_entry_guard_preserves_prior_has_effects_and_recovers(){
    let mut r=Runtime::for_test();r.execute("var ir=new Set([1,2]),iCalls=0,iPublished;var io={size:Infinity,has:function(k){iCalls++;iPublished={kept:k};return true;},keys:function(){throw 'unused';}};ir.intersection(io);iCalls=0;",&mut NoHost).unwrap();
    let cap=r.limits.test_collection_entries;r.limits.test_collection_entries=Some((1,16384));let error=r.execute("ir.intersection(io);",&mut NoHost).unwrap_err();assert!(error.contains("Collection entry limit"),"{error}");assert!(r.transient_registration_is_empty());r.limits.test_collection_entries=cap;
    r.execute("if(iCalls!==2||iPublished.kept!==2||ir.size!==2)throw 'prior effects';if(Array.from(ir.intersection(new Set([2]))).join(',')!=='2')throw 'fresh';",&mut NoHost).unwrap();
}

#[test]
fn set_intersection_work_step_deadline_retained_refusals_recover(){
    for mode in 0..4{
        let mut r=Runtime::for_test();r.execute("var ir=new Set([1]),io=new Set([1]);ir.intersection(io);0;",&mut NoHost).unwrap();let Value::Object(id)=r.binding_value(r.global_environment,"ir").unwrap() else{panic!("receiver")};let other=r.binding_value(r.global_environment,"io").unwrap();let retained=r.limits.heap.retained_values;r.begin_job();
        if mode==0{r.copy_bytes=0;}else if mode==1{r.steps=0;}else if mode==2{r.steps=256;r.job_deadline=std::time::Instant::now();}else{r.limits.heap.retained_values=r.value_bytes;}
        let error=r.set_intersection(id,&other,&mut NoHost).unwrap_err();assert!(error.exception.is_none(),"{}",error.message);assert_eq!(r.collection(id,Kind::Set).unwrap().ordered.len(),1);assert!(r.transient_registration_is_empty());
        r.limits.heap.retained_values=retained;r.begin_job();let Value::Object(out)=r.set_intersection(id,&other,&mut NoHost).unwrap() else{panic!("result")};assert_eq!(r.collection(out,Kind::Set).unwrap().ordered.len(),1);
    }
}
