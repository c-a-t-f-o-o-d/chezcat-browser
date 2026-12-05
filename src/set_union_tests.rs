//! Original Set union ordering, set-like protocol and refusal witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self,_:u32,_:&str)->Result<Value,String>{Err("No native reads".into())}
    fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{Err("No native writes".into())}
    fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{Err("No native calls".into())}
}
fn succeeds(s:&str){Runtime::for_test().execute(s,&mut NoHost).unwrap();}

#[test]
fn set_union_metadata_brands_and_intrinsic_result(){succeeds(r#"
var f=Set.prototype.union,d=Object.getOwnPropertyDescriptor(Set.prototype,'union');
if(f.name!=='union'||f.length!==1||!d.writable||d.enumerable||!d.configurable||Object.hasOwn(f,'prototype'))throw 'metadata';
var caught;try{new f();}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'constructible';
var calls=0,poison={get size(){calls++;throw 'size';}};
for(var receiver of [null,undefined,{},Set.prototype,new Map(),new WeakSet(),new Proxy({},{})]){
 caught=undefined;try{f.call(receiver,poison);}catch(e){caught=e;}if(!(caught instanceof TypeError)||calls)throw 'brand before reads';
}
var s=new Set(),out=f.call(s,new Set());if(out===s||!(out instanceof Set)||Object.getPrototypeOf(out)!==Set.prototype||out.size)throw 'empty intrinsic result';
if(Array.from(new Set([1]).union(new Map([[2,'ignored'],[1,'duplicate']]))).join(',')!=='1,2')throw 'Map setlike';
for(var other of [null,undefined,1,'abc',false]){caught=undefined;try{s.union(other);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'other object';}
"#);}

#[test]
fn set_union_independent_all_four_element_pair_oracle(){
    let mut r=Runtime::for_test();
    for left in 0u32..16 {for right in 0u32..16 {
        let a:Vec<i32>=(0..4).rev().filter(|n|left&(1<<n)!=0).map(|n|n-2).collect();
        let b:Vec<i32>=(0..4).filter(|n|right&(1<<n)!=0).map(|n|n-2).collect();
        let mut expected=a.clone();for value in &b{if !expected.contains(value){expected.push(*value);}}
        let list=|v:&[i32]|v.iter().map(i32::to_string).collect::<Vec<_>>().join(",");
        let source=format!("var left=new Set([{}]),right=new Set([{}]);if(Array.from(left.union(right)).join(',')!=='{}'||Array.from(left).join(',')!=='{}'||Array.from(right).join(',')!=='{}')throw 'finite set oracle';",list(&a),list(&b),list(&expected),list(&a),list(&b));
        r.execute(&source,&mut NoHost).unwrap_or_else(|e|panic!("left{left}/right{right}: {e}"));
    }}
}

#[test]
fn set_union_identity_nan_zero_exact_strings_and_first_encounter_order(){succeeds(r#"
var a={toString:function(){throw 'coercion';},[Symbol.toPrimitive]:function(){throw 'coercion';}},b={},f=function(){},g=function(){},s=Symbol('s'),t=Symbol('s');
var left=new Set([a,f,s,NaN,-0,'\ud800','😀']),right=new Set([a,b,g,t,NaN,0,'\ufffd','\ud83d\ude00']);
var actual=Array.from(left.union(right)),expected=[a,f,s,NaN,0,'\ud800','😀',b,g,t,'\ufffd'];
if(actual.length!==expected.length)throw 'unique keys';for(var i=0;i<expected.length;i++){if(i===3){if(actual[i]===actual[i])throw 'NaN';}else if(actual[i]!==expected[i])throw 'identity/order';}if(1/actual[4]!==Infinity)throw 'canonical zero';
"#);}

#[test]
fn set_union_size_conversion_getter_order_and_unused_has_validation(){succeeds(r#"
var log='',hasCalls=0,index=0,other={get size(){log+='s';return {valueOf:function(){log+='x';return -0.5;}};},get has(){log+='h';return function(){hasCalls++;throw 'unused has';};},get keys(){log+='k';return function(){if(this!==other||arguments.length)throw 'keys receiver';log+='i';return {get next(){log+='g';return function(){log+='t';return index++?{done:true}:{value:3,done:false};};}};};}};
if(Array.from(new Set([1]).union(other)).join(',')!=='1,3'||log!=='sxhkigtt'||hasCalls)throw 'extraction order';
for(var raw of [NaN,undefined,-1,-Infinity,BigInt(1),Symbol()]){
 var reads='',bad={get size(){reads+='s';return raw;},get has(){reads+='h';return function(){};},get keys(){reads+='k';return function(){throw 'never';};}},caught;
 try{new Set().union(bad);}catch(e){caught=e;}
 if(reads!=='s'||!(caught instanceof ((raw===-1||raw===-Infinity)?RangeError:TypeError)))throw 'size validation stop';
}
for(var size of [Infinity,0,-0.5,'2',false,null]){var ok={size:size,has:function(){throw 'unused';},keys:function(){return [4][Symbol.iterator]();}};if(!new Set().union(ok).has(4))throw 'valid size';}
var keysRead=0,caught;try{new Set().union({size:0,has:1,get keys(){keysRead++;throw 'never';}});}catch(e){caught=e;}if(!(caught instanceof TypeError)||keysRead)throw 'has validation before keys';
caught=undefined;try{new Set().union({size:0,has:function(){},keys:1});}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'keys callable';
"#);}

#[test]
fn set_union_snapshot_after_iterator_acquisition_cached_next_and_reentrancy(){succeeds(r#"
var receiver=new Set([1]),index=0,reads=0,it={get next(){reads++;receiver.add(6);return function(){if(index++===0){receiver.delete(1);receiver.add(7);Object.defineProperty(it,'next',{value:function(){throw 'replacement next';},configurable:true});if(Array.from(new Set([9]).union(new Set([10]))).join(',')!=='9,10')throw 'nested';return {value:8,done:false};}return {done:true};};}},other={get size(){receiver.add(2);return 0;},get has(){receiver.add(3);return function(){throw 'unused';};},get keys(){receiver.add(4);return function(){receiver.add(5);return it;};},get [Symbol.iterator](){throw 'not iterator input';}};
Object.defineProperty(it,'next',{get:Object.getOwnPropertyDescriptor(it,'next').get,configurable:true});
var out=receiver.union(other);if(reads!==1||Array.from(out).join(',')!=='1,2,3,4,5,6,8'||Array.from(receiver).join(',')!=='2,3,4,5,6,7')throw 'snapshot timing';
var fn=function(){};fn.size=0;fn.has=function(){throw 'unused';};fn.keys=function(){return [2,2,3][Symbol.iterator]();};if(Array.from(new Set([1]).union(fn)).join(',')!=='1,2,3')throw 'callable setlike duplicates';
"#);}

#[test]
fn set_union_ignores_author_constructor_species_add_and_has(){succeeds(r#"
var C=Set,add=Set.prototype.add,has=Set.prototype.has,f=Set.prototype.union,receiver=new Set([1]),calls=0,other={size:0,has:function(){throw 'unused';},keys:function(){return [1,2,2][Symbol.iterator]();}};
Object.defineProperty(receiver,'constructor',{get:function(){calls++;throw 'constructor';}});Object.defineProperty(Set,Symbol.species,{get:function(){calls++;throw 'species';},configurable:true});
for(var name of ['add','has'])Object.defineProperty(Set.prototype,name,{get:function(){calls++;throw 'method';},configurable:true});Set=function(){throw 'global constructor';};var out=f.call(receiver,other);Set=C;
Object.defineProperty(Set.prototype,'add',{value:add,writable:true,configurable:true});Object.defineProperty(Set.prototype,'has',{value:has,writable:true,configurable:true});delete Set[Symbol.species];if(calls||Object.getPrototypeOf(out)!==Set.prototype||Array.from(out).join(',')!=='1,2')throw 'intrinsic paths';
"#);}

#[test]
fn set_union_abrupt_iterator_paths_do_not_close_and_keep_prior_effects(){succeeds(r#"
var marker={},published;
for(var stage of ['size','has','keys','call','nextGetter','next','done','value']){
 var closed=0,it={get next(){if(stage==='nextGetter')throw marker;return function(){published={kept:stage};if(stage==='next')throw marker;return {get done(){if(stage==='done')throw marker;return false;},get value(){throw marker;}};};},return:function(){closed++;throw 'not closed';}},other={get size(){if(stage==='size')throw marker;return 0;},get has(){if(stage==='has')throw marker;return function(){throw 'unused';};},get keys(){if(stage==='keys')throw marker;return function(){if(stage==='call')throw marker;return it;};}},caught;
 try{new Set([1]).union(other);}catch(e){caught=e;}if(caught!==marker||closed)throw 'abrupt/no close';if((stage==='next'||stage==='done'||stage==='value')&&published.kept!==stage)throw 'prior effects';
}
if(Array.from(new Set([1]).union(new Set([2]))).join(',')!=='1,2')throw 'fresh recovery';
"#);}

#[test]
fn set_union_entry_guard_is_fatal_preserves_author_effects_and_recovers(){
    let mut r=Runtime::for_test();r.execute("var us=new Set([1]),uCalls=0,uClosed=0,uPublished;var uOther={size:0,has:function(){},keys:function(){return {next:function(){uCalls++;uPublished={kept:7};return {value:2,done:false};},return:function(){uClosed++;return {};}};}};",&mut NoHost).unwrap();
    let cap=r.limits.test_collection_entries;r.limits.test_collection_entries=Some((1,16384));
    let error=r.execute("us.union(uOther);",&mut NoHost).unwrap_err();assert!(error.contains("Collection entry limit"),"{error}");assert!(r.transient_registration_is_empty());r.limits.test_collection_entries=cap;
    r.execute("if(uCalls!==1||uClosed||uPublished.kept!==7||Array.from(us).join(',')!=='1')throw 'prior effects/fatal no close';if(Array.from(us.union(new Set([2]))).join(',')!=='1,2')throw 'fresh';",&mut NoHost).unwrap();
}

#[test]
fn set_union_work_step_deadline_retained_refusals_recover(){
    // Exercise union after normal first-use method initialization. A failure
    // inside deferred identity initialization deliberately never retries; its
    // separate safety witnesses remain unchanged and are qualified alongside.
    for mode in 0..4{
        let mut r=Runtime::for_test();r.execute("var ur=new Set([1]),uo=new Set([2]);ur.union(uo);0;",&mut NoHost).unwrap();let Value::Object(id)=r.binding_value(r.global_environment,"ur").unwrap() else{panic!("receiver")};let other=r.binding_value(r.global_environment,"uo").unwrap();let retained=r.limits.heap.retained_values;r.begin_job();
        if mode==0{r.copy_bytes=0;}else if mode==1{r.steps=0;}else if mode==2{r.steps=256;r.job_deadline=std::time::Instant::now();}else{r.limits.heap.retained_values=r.value_bytes;}
        let error=r.set_union(id,&other,&mut NoHost).unwrap_err();assert!(error.exception.is_none(),"{}",error.message);assert_eq!(r.collection(id,Kind::Set).unwrap().ordered.len(),1);assert!(r.transient_registration_is_empty());
        r.limits.heap.retained_values=retained;r.begin_job();let Value::Object(out)=r.set_union(id,&other,&mut NoHost).unwrap() else{panic!("result")};assert_eq!(r.collection(out,Kind::Set).unwrap().ordered.len(),2);
    }
}
