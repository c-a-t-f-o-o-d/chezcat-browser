//! Original duplicate, live membership, ordering and refusal witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self,_:u32,_:&str)->Result<Value,String>{Err("No native reads".into())}
    fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{Err("No native writes".into())}
    fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{Err("No native calls".into())}
}
fn succeeds(s:&str){Runtime::for_test().execute(s,&mut NoHost).unwrap();}

#[test]
fn set_symmetric_difference_metadata_brands_and_intrinsic_result(){succeeds(r#"
var f=Set.prototype.symmetricDifference,d=Object.getOwnPropertyDescriptor(Set.prototype,'symmetricDifference');
if(f.name!=='symmetricDifference'||f.length!==1||!d.writable||d.enumerable||!d.configurable||Object.hasOwn(f,'prototype'))throw 'metadata';
var caught;try{new f();}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'constructible';
var reads=0,other={get size(){reads++;throw 'read';}};
for(var receiver of [null,undefined,{},Set.prototype,new Map(),new WeakSet(),new Proxy({},{})]){caught=undefined;try{f.call(receiver,other);}catch(e){caught=e;}if(!(caught instanceof TypeError)||reads)throw 'brand before reads';}
var s=new Set([1]),out=s.symmetricDifference(new Set());if(out===s||Object.getPrototypeOf(out)!==Set.prototype||!out.has(1)||s.size!==1)throw 'intrinsic';
"#);}

#[test]
fn set_symmetric_difference_independent_all_four_element_pair_oracle(){
    let mut r=Runtime::for_test();
    for left in 0u32..16 {for right in 0u32..16 {
        let a:Vec<i32>=(0..4).rev().filter(|n|left&(1<<n)!=0).map(|n|n-2).collect();
        let b:Vec<i32>=(0..4).filter(|n|right&(1<<n)!=0).map(|n|n-2).collect();
        let expected:Vec<i32>=a.iter().copied().filter(|v|!b.contains(v)).chain(b.iter().copied().filter(|v|!a.contains(v))).collect();
        let list=|v:&[i32]|v.iter().map(i32::to_string).collect::<Vec<_>>().join(",");
        let source=format!("var left=new Set([{}]),right=new Set([{}]);if(Array.from(left.symmetricDifference(right)).join(',')!=='{}'||Array.from(left).join(',')!=='{}'||Array.from(right).join(',')!=='{}')throw 'finite symmetric difference oracle';",list(&a),list(&b),list(&expected),list(&a),list(&b));
        r.execute(&source,&mut NoHost).unwrap_or_else(|e|panic!("left{left}/right{right}: {e}"));
    }}
}

#[test]
fn set_symmetric_difference_record_order_size_validation_and_unused_has(){succeeds(r#"
for(var size of [0,1,Infinity,-0.5,2.9]){var log='',other={get size(){log+='s';return {valueOf:function(){log+='x';return size;}};},get has(){log+='h';return function(){throw 'unused has';};},get keys(){log+='k';return function(){'use strict';if(this!==other||arguments.length)throw 'keys args';log+='c';return [2,3][Symbol.iterator]();};}};if(Array.from(new Set([1,2]).symmetricDifference(other)).join(',')!=='1,3'||log!=='sxhkc')throw 'record order';}
for(var bad of [NaN,undefined,'no',-1,-Infinity,BigInt(1),Symbol()]){var reads=0,o={size:bad,get has(){reads++;throw 'late';}},caught=undefined;try{new Set().symmetricDifference(o);}catch(e){caught=e;}if(!(caught instanceof Error)||reads)throw 'size validation';}
for(var primitive of [null,undefined,1,'x',true]){var caught=undefined;try{new Set().symmetricDifference(primitive);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'primitive';}
for(var method of [null,undefined,1,{}]){for(var name of ['has','keys']){var o={size:0,has:function(){},keys:function(){}};o[name]=method;var caught=undefined;try{new Set().symmetricDifference(o);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'method validation';}}
"#);}

#[test]
fn set_symmetric_difference_duplicate_keys_do_not_blindly_toggle(){succeeds(r#"
var receiver=new Set([1,2,3]),other={size:0,has:function(){throw 'unused';},keys:function(){return [2,2,4,4,4,1,1][Symbol.iterator]();}};
if(Array.from(receiver.symmetricDifference(other)).join(',')!=='3,4'||Array.from(receiver).join(',')!=='1,2,3')throw 'duplicate yields/order';
var self=new Set([1,2]);if(self.symmetricDifference(self).size||self.size!==2)throw 'self input';
"#);}

#[test]
fn set_symmetric_difference_acquisition_snapshot_and_live_membership_between_duplicates(){succeeds(r#"
var receiver=new Set([1,2]),reads=0,index=0,it={get next(){reads++;receiver.add(3);return function(){Object.defineProperty(it,'next',{value:function(){throw 'replacement';},configurable:true});index++;if(index<=2)return {value:3,done:false};if(index===3){receiver.delete(2);return {value:2,done:false};}if(index===4){receiver.add(4);return {value:4,done:false};}if(index===5){receiver.delete(4);return {value:4,done:false};}if(index===6){receiver.add(2);return {value:2,done:false};}return {done:true};};}},other={size:0,has:function(){throw 'unused';},keys:function(){if(this!==other||arguments.length)throw 'keys args';receiver.delete(1);return it;}};
if(Array.from(receiver.symmetricDifference(other)).join(',')!=='4'||Array.from(receiver).join(',')!=='3,2'||reads!==1)throw 'snapshot/live membership/cache';
var r=new Set([1]),n=0,o={size:0,has:function(){throw 'unused';},keys:function(){return {next:function(){n++;if(n===1){r.clear();if(Array.from(new Set([7]).symmetricDifference(new Set([8]))).join(',')!=='7,8')throw 'nested';return {value:1,done:false};}return {done:true};}};}};if(Array.from(r.symmetricDifference(o)).join(',')!=='1')throw 'snapshot survives clear/live absent duplicate';
"#);}

#[test]
fn set_symmetric_difference_identity_nan_zero_symbols_and_exact_raw_keys(){succeeds(r#"
var a={toString:function(){throw 'coercion';},[Symbol.toPrimitive]:function(){throw 'coercion';}},b={},f=function(){},s=Symbol('s'),t=Symbol('s');
var left=new Set([a,f,s,NaN,-0,'\ud800','😀']),other={size:0,has:function(){throw 'unused';},keys:function(){return [a,a,NaN,0,'\ud83d\ude00',b,t,'\ufffd',b,t][Symbol.iterator]();}},out=Array.from(left.symmetricDifference(other));
if(out.length!==6||out[0]!==f||out[1]!==s||out[2]!=='\ud800'||out[3]!==b||out[4]!==t||out[5]!=='\ufffd')throw 'identity/order';
var zero=Array.from(new Set().symmetricDifference({size:0,has:function(){},keys:function(){return [-0,0,NaN,NaN][Symbol.iterator]();}}));if(zero.length!==2||1/zero[0]!==Infinity||zero[1]===zero[1])throw 'canonical zeros/NaN';
"#);}

#[test]
fn set_symmetric_difference_intrinsic_result_ignores_constructor_species_and_methods(){succeeds(r#"
var C=Set,method=Set.prototype.symmetricDifference,left=new Set([1,2]),calls=0,originals={},other={size:0,has:function(){throw 'unused';},keys:function(){return [2,3][Symbol.iterator]();}};
Object.defineProperty(left,'constructor',{get:function(){calls++;throw 'constructor';}});Object.defineProperty(Set,Symbol.species,{get:function(){calls++;throw 'species';},configurable:true});
for(var name of ['add','has','delete']){originals[name]=Set.prototype[name];Object.defineProperty(Set.prototype,name,{get:function(){calls++;throw 'method';},configurable:true});}Set=function(){throw 'global constructor';};var out=method.call(left,other);Set=C;
for(var name of ['add','has','delete'])Object.defineProperty(Set.prototype,name,{value:originals[name],writable:true,configurable:true});delete Set[Symbol.species];if(calls||Object.getPrototypeOf(out)!==Set.prototype||Array.from(out).join(',')!=='1,3')throw 'intrinsic';
"#);}

#[test]
fn set_symmetric_difference_abrupt_iterator_paths_no_close_preserve_prior_effects(){succeeds(r#"
var marker={},published,closed=0;
for(var stage of ['call','nextGetter','next','done','value']){var receiver=new Set([1]),it={get next(){if(stage==='nextGetter'){published={kept:stage};throw marker;}return function(){published={kept:stage};receiver.add(2);if(stage==='next')throw marker;return {get done(){if(stage==='done')throw marker;return false;},get value(){throw marker;}};};},return:function(){closed++;throw 'no close';}},other={size:0,has:function(){throw 'unused';},keys:function(){if(stage==='call'){published={kept:stage};throw marker;}return it;}},caught=undefined;try{receiver.symmetricDifference(other);}catch(e){caught=e;}if(caught!==marker||closed||published.kept!==stage)throw 'abrupt/effects';}
if(Array.from(new Set([3,4]).symmetricDifference(new Set([4,5]))).join(',')!=='3,5')throw 'fresh';
"#);}

#[test]
fn set_symmetric_difference_entry_guard_preserves_prior_iterator_effects_without_close(){
    let mut r=Runtime::for_test();r.execute("var sr=new Set([1]),sPublished,sCalls=0,sClosed=0;var so={size:0,has:function(){throw 'unused';},keys:function(){return {next:function(){sCalls++;sPublished={kept:sCalls};return {value:2,done:false};},return:function(){sClosed++;return {};}};}};sr.symmetricDifference(new Set());",&mut NoHost).unwrap();
    let cap=r.limits.test_collection_entries;r.limits.test_collection_entries=Some((1,16384));let error=r.execute("sr.symmetricDifference(so);",&mut NoHost).unwrap_err();assert!(error.contains("Collection entry limit"),"{error}");assert!(r.transient_registration_is_empty());r.limits.test_collection_entries=cap;
    r.execute("if(sCalls!==1||sPublished.kept!==1||sClosed||sr.size!==1)throw 'prior effects/no close';if(Array.from(sr.symmetricDifference(new Set([2]))).join(',')!=='1,2')throw 'fresh';",&mut NoHost).unwrap();
}

#[test]
fn set_symmetric_difference_work_step_deadline_retained_refusals_recover(){
    for mode in 0..4{
        let mut r=Runtime::for_test();r.execute("var sr=new Set([1]),so=new Set([1]);sr.symmetricDifference(so);0;",&mut NoHost).unwrap();let Value::Object(id)=r.binding_value(r.global_environment,"sr").unwrap() else{panic!("receiver")};let other=r.binding_value(r.global_environment,"so").unwrap();let retained=r.limits.heap.retained_values;r.begin_job();
        if mode==0{r.copy_bytes=0;}else if mode==1{r.steps=0;}else if mode==2{r.steps=256;r.job_deadline=std::time::Instant::now();}else{r.limits.heap.retained_values=r.value_bytes;}
        let error=r.set_symmetric_difference(id,&other,&mut NoHost).unwrap_err();assert!(error.exception.is_none(),"{}",error.message);assert_eq!(r.collection(id,Kind::Set).unwrap().ordered.len(),1);assert!(r.transient_registration_is_empty());
        r.limits.heap.retained_values=retained;r.begin_job();let Value::Object(out)=r.set_symmetric_difference(id,&other,&mut NoHost).unwrap() else{panic!("result")};assert_eq!(r.collection(out,Kind::Set).unwrap().ordered.len(),0);
    }
}
