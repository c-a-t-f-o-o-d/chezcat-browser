//! Original Map insertion, callback mutation and checked-store witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self,_:u32,_:&str)->Result<Value,String>{Err("No native reads".into())}
    fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{Err("No native writes".into())}
    fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{Err("No native calls".into())}
}
fn succeeds(s:&str){Runtime::for_test().execute(s,&mut NoHost).unwrap();}

#[test]
fn map_get_or_insert_metadata_brands_and_existing_undefined(){succeeds(r#"
for(var name of ['getOrInsert','getOrInsertComputed']){var f=Map.prototype[name],d=Object.getOwnPropertyDescriptor(Map.prototype,name);if(f.name!==name||f.length!==2||!d.writable||d.enumerable||!d.configurable||Object.hasOwn(f,'prototype'))throw 'metadata';var caught;try{new f();}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'constructible';for(var receiver of [null,undefined,{},new Set(),new WeakMap(),new Proxy({},{})]){caught=undefined;try{f.call(receiver,'x',function(){throw 'callback';});}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'brand';}}
var m=new Map([['x',undefined]]),calls=0;if(m.getOrInsert('x',4)!==undefined||m.getOrInsertComputed('x',function(){calls++;return 5;})!==undefined||calls||m.size!==1)throw 'existing undefined';if(m.getOrInsert('y',undefined)!==undefined||!m.has('y')||m.size!==2)throw 'absent undefined';if(m.getOrInsert()!==undefined||!m.has(undefined))throw 'default arguments';
"#);}

#[test]
fn map_get_or_insert_independent_key_identity_and_canonical_zero(){succeeds(r#"
var m=new Map(),a={},b={},s=Symbol('s'),t=Symbol('s'),fn=function(){},keys=[a,b,s,t,fn,NaN,-0,'0','\ud800','\ufffd','😀'],calls=0;
for(var i=0;i<keys.length;i++){if(m.getOrInsert(keys[i],i)!==i)throw 'insert';}
for(var i=0;i<keys.length;i++){if(m.getOrInsert(keys[i],99)!==i||m.getOrInsertComputed(keys[i],function(){calls++;})!==i)throw 'hit identity';}if(calls||m.size!==keys.length||m.get(0)!==6||m.get(0/0)!==5)throw 'key equivalence';
var actual=Array.from(m.keys());for(var i=0;i<keys.length;i++){if(i===5){if(actual[i]===actual[i])throw 'NaN';}else if(actual[i]!==keys[i])throw 'key order';}if(1/actual[6]!==Infinity)throw 'stored positive zero';
var poison={toString:function(){throw 'coercion';},valueOf:function(){throw 'coercion';},[Symbol.toPrimitive]:function(){throw 'coercion';}};if(m.getOrInsert(poison,12)!==12||m.getOrInsertComputed(poison,function(){throw 'hit';})!==12)throw 'no coercion';
for(var n=-50;n<=50;n++){var x=new Map();if(x.getOrInsert(n,n*n)!==n*n||x.getOrInsert(n,-1)!==n*n||x.size!==1)throw 'integer oracle';}
"#);}

#[test]
fn map_get_or_insert_computed_validation_exact_arguments_and_callback_skip(){succeeds(r#"
var m=new Map([['hit',7]]),calls=0;for(var bad of [undefined,null,3,{},'x']){var caught;try{m.getOrInsertComputed('hit',bad);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'validate before hit';}if(m.getOrInsertComputed('hit',function(){throw 'skip';})!==7)throw 'hit';
var key={},out={};if(m.getOrInsertComputed(key,function(k){'use strict';calls++;if(this!==undefined||arguments.length!==1||k!==key)throw 'arguments';return out;})!==out||m.get(key)!==out||calls!==1)throw 'computed result';
var z=new Map();if(z.getOrInsertComputed(-0,function(k){'use strict';if(this!==undefined||arguments.length!==1||1/k!==Infinity)throw 'canonical argument';return undefined;})!==undefined||!z.has(0)||1/z.keys().next().value!==Infinity)throw 'zero undefined';
"#);}

#[test]
fn map_get_or_insert_callback_rechecks_mutations_order_live_iterators_and_nested_calls(){succeeds(r#"
var m=new Map([['a',1]]),it=m.keys();if(it.next().value!=='a')throw 'initial';var f=Map.prototype.getOrInsertComputed;
var v=f.call(m,'x',function(k){m.set('b',2);m.set(k,'temporary');m.set('c',3);return 'computed';});if(v!=='computed'||m.get('x')!=='computed'||Array.from(m.keys()).join(',')!=='a,b,x,c'||it.next().value!=='b'||it.next().value!=='x'||it.next().value!=='c'||!it.next().done)throw 'recheck update/order';
var n=new Map([['old',1]]);n.getOrInsertComputed('x',function(k){n.clear();n.set(k,1);n.delete(k);n.set('between',2);return 9;});if(Array.from(n.keys()).join(',')!=='between,x'||n.get('x')!==9)throw 'clear/delete/reinsert';
var q=new Map();if(q.getOrInsertComputed('same',function(k){var inner=q.getOrInsertComputed(k,function(){return 'inner';});if(inner!=='inner')throw 'nested';return 'outer';})!=='outer'||q.size!==1||q.get('same')!=='outer')throw 'nested overwrite';
"#);}

#[test]
fn map_get_or_insert_native_store_ignores_overridden_methods_and_constructor(){succeeds(r#"
var insert=Map.prototype.getOrInsert,compute=Map.prototype.getOrInsertComputed,ctor=Map,get=Map.prototype.get,set=Map.prototype.set,has=Map.prototype.has,m=new Map(),calls=0;
for(var name of ['get','set','has'])Object.defineProperty(Map.prototype,name,{get:function(){calls++;throw 'method hook';},configurable:true});Map=function(){throw 'constructor';};
if(insert.call(m,'a',1)!==1||compute.call(m,'b',function(){return 2;})!==2||compute.call(m,'a',function(){throw 'existing';})!==1)throw 'native';Map=ctor;Object.defineProperty(Map.prototype,'get',{value:get,writable:true,configurable:true});Object.defineProperty(Map.prototype,'set',{value:set,writable:true,configurable:true});Object.defineProperty(Map.prototype,'has',{value:has,writable:true,configurable:true});if(calls||m.get('a')!==1||m.get('b')!==2)throw 'hooks';
"#);}

#[test]
fn map_get_or_insert_abrupt_callback_keeps_identity_and_prior_author_effects(){succeeds(r#"
var m=new Map(),marker={},published,caught;try{m.getOrInsertComputed('x',function(k){published={kept:4};m.set(k,'author');m.set('y',2);throw marker;});}catch(e){caught=e;}if(caught!==marker||published.kept!==4||m.get('x')!=='author'||m.get('y')!==2||m.size!==2)throw 'prior effects';if(m.getOrInsertComputed('fresh',function(){return 3;})!==3)throw 'fresh';
"#);}

#[test]
fn map_get_or_insert_real_entry_limit_hit_skip_and_callback_recheck(){
    let mut r=Runtime::for_test();
    r.execute("var mi=new Map([['hit',undefined]]),mc=new Map(),miCalls=0,miPublished;",&mut NoHost).unwrap();
    let limit=r.limits.test_collection_entries;r.limits.test_collection_entries=Some((1,16384));
    r.execute("if(mi.getOrInsert('hit',4)!==undefined||mi.getOrInsertComputed('hit',function(){throw 'skip';})!==undefined)throw 'hit cap';if(mc.getOrInsertComputed('x',function(k){miCalls++;mc.set(k,1);return 9;})!==9||mc.get('x')!==9||mc.size!==1)throw 'callback recheck at cap';",&mut NoHost).unwrap();
    let error=r.execute("mi.getOrInsertComputed('new',function(){miCalls++;miPublished={kept:7};return 8;});",&mut NoHost).unwrap_err();
    assert!(error.contains("Collection entry limit"),"{error}");assert!(r.transient_registration_is_empty());r.limits.test_collection_entries=limit;
    r.execute("if(miCalls!==2||miPublished.kept!==7||mi.has('new')||mi.size!==1)throw 'failure effects';if(mi.getOrInsert('fresh',3)!==3)throw 'fresh recovery';",&mut NoHost).unwrap();
}

#[test]
fn map_get_or_insert_work_step_deadline_retained_refusals_recover(){
    for mode in 0..4 {
        let mut r=Runtime::for_test();r.begin_job();
        let Value::Object(id)=r.construct_collection(Kind::Map,&[],None,&mut NoHost).unwrap() else{panic!("Map")};
        let before=r.value_bytes;let retained=r.limits.heap.retained_values;r.begin_job();
        if mode==0{r.copy_bytes=0;}else if mode==1{r.steps=0;}else if mode==2{r.steps=256;r.job_deadline=std::time::Instant::now();}else{r.limits.heap.retained_values=before;}
        let error=r.map_get_or_insert(id,&Value::String("new".into()),&Value::String("value".into()),false,&mut NoHost).unwrap_err();
        assert!(error.exception.is_none(),"{}",error.message);assert!(r.collection(id,Kind::Map).unwrap().ordered.is_empty());assert_eq!(r.value_bytes,before);assert!(r.transient_registration_is_empty());
        r.limits.heap.retained_values=retained;r.begin_job();assert!(matches!(r.map_get_or_insert(id,&Value::Number(0.0),&Value::Number(3.0),false,&mut NoHost).unwrap(),Value::Number(n) if n==3.0));
    }
}
#[test]
fn equality_of_keys_and_elements_keeps_big_integers_of_different_value_apart(){
    succeeds(r#"
var near=9007199254740992n,next=9007199254740993n,far=100000000000000000000n,farther=100000000000000000001n;
if(Object.is(1n,2n)||Object.is(near,next)||Object.is(far,farther)||!Object.is(2n,2n)||!Object.is(far,100000000000000000000n)||!Object.is(0n,0n)||Object.is(1n,1)||Object.is(0n,0))throw 'SameValue of big integers';
var list=[1n,near,far];if(list.includes(2n)||list.includes(next)||list.includes(farther)||!list.includes(far)||!list.includes(9007199254740992n)||list.includes(1))throw 'SameValueZero in includes';
if(list.indexOf(next)!==-1||list.indexOf(near)!==1||list.lastIndexOf(farther)!==-1||list.lastIndexOf(far)!==2)throw 'strict equality in index searches';
var map=new Map([[1n,'one'],[near,'near'],[next,'next'],[far,'far'],[farther,'farther']]);if(map.size!==5||map.get(near)!=='near'||map.get(next)!=='next'||map.get(far)!=='far'||map.get(farther)!=='farther'||map.has(2n)||map.has(1)||map.get(9007199254740992)!==undefined)throw 'keys of a map';
map.set(100000000000000000001n,'again');if(map.size!==5||map.get(farther)!=='again'||map.get(far)!=='far')throw 'equal big integer replaces its own key alone';
var set=new Set([1n,2n,2n,near,next,far,farther,100000000000000000000n]);if(set.size!==6||!set.has(next)||set.has(3n)||!set.delete(near)||set.has(near)||!set.has(next))throw 'values of a set';
"#);
}

#[test]
fn map_reads_the_adder_once_before_iteration_and_gets_each_key_before_its_value() {
    succeeds(r#"
var log='',set=Map.prototype.set;
Object.defineProperty(Map.prototype,'set',{get:function(){
    log+='s';return function(k,v){log+='a';return set.call(this,k,v);};
}});
function pair(k,v){
    var p={};
    Object.defineProperty(p,'0',{get:function(){log+='k';return k;}});
    Object.defineProperty(p,'1',{get:function(){log+='v';return v;}});
    return p;
}
var input={};
input[Symbol.iterator]=function(){log+='i';return [pair(1,3),pair(2,4)].values();};
var m=new Map(input);
if(log!=='sikvakva'||m.get(1)!==3||m.get(2)!==4)throw log;
"#);
}

#[test]
fn map_visits_live_growth_and_iterators_follow_entries_added_after_clear() {
    succeeds(r#"
var m=new Map([['a',1],['b',2]]),receiver={},log='';
m.forEach(function(v,k,owner){
    if(arguments.length!==3||this!==receiver||owner!==m)throw 'callback';
    log+=k+v;if(k==='a')m.set('c',3);
},receiver);
if(log!=='a1b2c3')throw log;
var it=m.keys();
function step(value,done){
    var r=it.next();
    if(Object.getPrototypeOf(r)!==Object.prototype||Object.getOwnPropertyNames(r).join(',')!=='value,done')throw 'shape';
    for(var key of ['value','done']){
        var d=Object.getOwnPropertyDescriptor(r,key);
        if(!d.writable||!d.enumerable||!d.configurable)throw 'descriptor';
    }
    if(r.value!==value||r.done!==done)throw 'step';
}
step('a',false);m.clear();m.set('z',4);step('z',false);step(undefined,true);
"#);
}
