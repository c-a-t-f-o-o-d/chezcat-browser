//! Original finite-oracle, live traversal and early iterator-close witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self,_:u32,_:&str)->Result<Value,String>{Err("No native reads".into())}
    fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{Err("No native writes".into())}
    fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{Err("No native calls".into())}
}
fn succeeds(s:&str){Runtime::for_test().execute(s,&mut NoHost).unwrap();}

#[test]
fn set_predicates_metadata_and_brand_before_setlike_reads(){succeeds(r#"
for(var name of ['isDisjointFrom','isSubsetOf','isSupersetOf']){var f=Set.prototype[name],d=Object.getOwnPropertyDescriptor(Set.prototype,name);if(f.name!==name||f.length!==1||!d.writable||d.enumerable||!d.configurable||Object.hasOwn(f,'prototype'))throw 'metadata';var caught=undefined;try{new f();}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'constructible';var reads=0,other={get size(){reads++;throw 'read';}};for(var receiver of [null,undefined,{},Set.prototype,new Map(),new WeakSet(),new Proxy({},{})]){caught=undefined;try{f.call(receiver,other);}catch(e){caught=e;}if(!(caught instanceof TypeError)||reads)throw 'brand before getter';}}
"#);}

#[test]
fn set_predicates_independent_all_four_element_pair_oracle(){
    let mut r=Runtime::for_test();
    for left in 0u32..16 {for right in 0u32..16 {
        let a:Vec<i32>=(0..4).rev().filter(|n|left&(1<<n)!=0).collect();
        let b:Vec<i32>=(0..4).filter(|n|right&(1<<n)!=0).collect();
        let disjoint=!a.iter().any(|v|b.contains(v));let subset=a.iter().all(|v|b.contains(v));let superset=b.iter().all(|v|a.contains(v));
        let list=|v:&[i32]|v.iter().map(i32::to_string).collect::<Vec<_>>().join(",");
        let source=format!("var left=new Set([{}]),right=new Set([{}]);if(left.isDisjointFrom(right)!=={}||left.isSubsetOf(right)!=={}||left.isSupersetOf(right)!=={}||Array.from(left).join(',')!=='{}'||Array.from(right).join(',')!=='{}')throw 'finite predicate oracle';",list(&a),list(&b),disjoint,subset,superset,list(&a),list(&b));
        r.execute(&source,&mut NoHost).unwrap_or_else(|e|panic!("left{left}/right{right}: {e}"));
    }}
}

#[test]
fn set_predicates_validate_full_record_before_size_short_circuit(){succeeds(r#"
for(var name of ['isSubsetOf','isSupersetOf']){var log='',size=name==='isSubsetOf'?0:Infinity,o={get size(){log+='s';return {valueOf:function(){log+='x';return size;}};},get has(){log+='h';return function(){throw 'unused has';};},get keys(){log+='k';return function(){throw 'unused keys';};}};if(new Set([1])[name](o)!==false||log!=='sxhk')throw 'size fastfalse after record';var caught=undefined;try{new Set([1])[name]({size:size,has:function(){},keys:1});}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'validate even fastfalse';}
for(var name of ['isDisjointFrom','isSubsetOf','isSupersetOf']){for(var bad of [NaN,undefined,-1,-Infinity,BigInt(1),Symbol()]){var reads=0,o={size:bad,get has(){reads++;throw 'late';}},caught=undefined;try{new Set()[name](o);}catch(e){caught=e;}if(!(caught instanceof Error)||reads)throw 'size validation';}for(var primitive of [null,undefined,1,'x',true]){var caught=undefined;try{new Set()[name](primitive);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'primitive';}}
"#);}

#[test]
fn set_predicates_equal_size_has_branch_cached_calls_and_empty_cases(){succeeds(r#"
for(var name of ['isDisjointFrom','isSubsetOf']){var calls=[],other={size:2.9,has:function(k){'use strict';if(this!==other||arguments.length!==1)throw 'has args';calls.push(k);other.has=function(){throw 'replacement';};return name==='isSubsetOf'?{}:0;},keys:function(){throw 'unused keys';}};if(new Set([1,2])[name](other)!==true||calls.join(',')!=='1,2')throw 'equal branch/cache';}
var calls=0,o={size:Infinity,has:function(){calls++;return true;},keys:function(){throw 'unused';}};if(new Set([1,2]).isDisjointFrom(o)!==false||calls!==1)throw 'disjoint shortcircuit';calls=0;o.has=function(){calls++;return false;};if(new Set([1,2]).isSubsetOf(o)!==false||calls!==1)throw 'subset shortcircuit';
for(var size of [0,-0.5,Infinity]){var o={size:size,has:function(){throw 'empty has';},keys:function(){throw 'empty keys';}};if(!new Set().isDisjointFrom(o)||!new Set().isSubsetOf(o))throw 'empty has';}
var keys=0,o={size:0,has:function(){throw 'unused';},keys:function(){keys++;return [][Symbol.iterator]();}};if(!new Set().isSupersetOf(o)||keys!==1)throw 'empty superset still acquires';
"#);}

#[test]
fn set_predicates_has_branch_live_clear_delete_reinsert_and_append(){succeeds(r#"
for(var name of ['isDisjointFrom','isSubsetOf']){var receiver=new Set([1,2,3]),seen=[],once=false,other={size:Infinity,has:function(k){seen.push(k);if(k===1&&!once){once=true;receiver.delete(2);receiver.delete(1);receiver.add(1);receiver.add(4);}return name==='isSubsetOf';},keys:function(){throw 'unused';}};if(!receiver[name](other)||seen.join(',')!=='1,3,1,4')throw 'live reinsert';var cleared=new Set([5,6]),seen=[],o={size:Infinity,has:function(k){seen.push(k);if(k===5){cleared.clear();cleared.add(7);}return name==='isSubsetOf';},keys:function(){throw 'unused';}};if(!cleared[name](o)||seen.join(',')!=='5,7')throw 'live clear';}
"#);}

#[test]
fn set_predicates_external_live_membership_duplicates_and_cached_next(){succeeds(r#"
for(var name of ['isDisjointFrom','isSupersetOf']){var receiver=new Set([1,2]),reads=0,index=0,it={get next(){reads++;return function(){Object.defineProperty(it,'next',{value:function(){throw 'replacement';},configurable:true});index++;if(index<=2){if(name==='isDisjointFrom')receiver.delete(1);else receiver.add(3);return {value:name==='isDisjointFrom'?1:3,done:false};}return {done:true};};},get return(){throw 'exhaustion must not close';}},other={size:0,has:function(){throw 'unused';},keys:function(){'use strict';if(this!==other||arguments.length)throw 'keys args';return it;}};if(!receiver[name](other)||reads!==1)throw 'live membership/cached next';}
"#);}

#[test]
fn set_predicates_early_close_exact_receiver_no_arguments_and_no_result_getters(){succeeds(r#"
for(var name of ['isDisjointFrom','isSupersetOf']){var nexts=0,reads=0,closes=0,it={next:function(){nexts++;return {value:name==='isDisjointFrom'?1:3,done:false};},get return(){reads++;return function(){'use strict';if(this!==it||arguments.length)throw 'return args';closes++;return {get done(){throw 'no done';},get value(){throw 'no value';}};};}},other={size:0,has:function(){throw 'unused';},keys:function(){return it;}};if(new Set([1,2])[name](other)!==false||nexts!==1||reads!==1||closes!==1)throw 'early close';}
"#);}

#[test]
fn set_predicates_early_close_missing_null_noncallable_throw_and_result_validation(){succeeds(r#"
for(var name of ['isDisjointFrom','isSupersetOf']){for(var mode of ['missing','null','noncallable','getterThrow','callThrow','primitive','function']){var marker={},calls=0,it={next:function(){return {value:name==='isDisjointFrom'?1:3,done:false};}};if(mode==='null')it.return=null;if(mode==='noncallable')it.return=1;if(mode==='getterThrow')Object.defineProperty(it,'return',{get:function(){throw marker;}});if(mode==='callThrow')it.return=function(){calls++;throw marker;};if(mode==='primitive')it.return=function(){calls++;return 1;};if(mode==='function')it.return=function(){calls++;return function(){};};var other={size:0,has:function(){},keys:function(){return it;}},caught=undefined,out;try{out=new Set([1,2])[name](other);}catch(e){caught=e;}if(mode==='getterThrow'||mode==='callThrow'){if(caught!==marker)throw 'close throw';}else if(mode==='noncallable'||mode==='primitive'){if(!(caught instanceof TypeError))throw 'close type';}else if(caught!==undefined||out!==false)throw 'close normal';}}
"#);}

#[test]
fn set_predicates_iterator_step_failures_do_not_close_and_preserve_effects(){succeeds(r#"
var marker={},published,closed=0;
for(var name of ['isDisjointFrom','isSupersetOf']){for(var stage of ['nextGetter','next','done','value']){var it={get next(){if(stage==='nextGetter'){published={kept:stage};throw marker;}return function(){published={kept:stage};if(stage==='next')throw marker;return {get done(){if(stage==='done')throw marker;return false;},get value(){throw marker;}};};},get return(){closed++;throw 'no close';}},other={size:0,has:function(){},keys:function(){return it;}},caught=undefined;try{new Set([1,2])[name](other);}catch(e){caught=e;}if(caught!==marker||published.kept!==stage||closed)throw 'step failure';}}
if(!new Set([1]).isSupersetOf(new Set([1])))throw 'fresh';
"#);}

#[test]
fn set_predicates_exact_identity_nan_zero_symbols_and_raw_keys(){succeeds(r#"
var a={toString:function(){throw 'coercion';},[Symbol.toPrimitive]:function(){throw 'coercion';}},b={},s=Symbol('s'),t=Symbol('s'),left=new Set([a,s,NaN,-0,'\ud800','😀']);
if(!left.isSupersetOf(new Set([a,s,NaN,0,'\ud83d\ude00']))||!new Set([a,s]).isSubsetOf(left)||!left.isDisjointFrom(new Set([b,t,'\ufffd']))||left.isDisjointFrom(new Set([NaN])))throw 'identity';
"#);}

#[test]
fn set_predicates_work_step_deadline_retained_refusals_recover(){
    for method in ["isDisjointFrom","isSubsetOf","isSupersetOf"]{for mode in 0..4{
        let mut r=Runtime::for_test();r.execute("var pr=new Set([1]),po={get size(){var allocation={kept:1};return 1;},has:function(){return true;},keys:function(){return [1][Symbol.iterator]();}};pr.isDisjointFrom(po);pr.isSubsetOf(po);pr.isSupersetOf(po);0;",&mut NoHost).unwrap();let Value::Object(id)=r.binding_value(r.global_environment,"pr").unwrap() else{panic!("receiver")};let other=r.binding_value(r.global_environment,"po").unwrap();let retained=r.limits.heap.retained_values;r.begin_job();
        if mode==0{r.copy_bytes=0;}else if mode==1{r.steps=0;}else if mode==2{r.steps=256;r.job_deadline=std::time::Instant::now();}else{r.limits.heap.retained_values=r.value_bytes;}
        let error=r.set_predicate(id,&other,method,&mut NoHost).unwrap_err();assert!(error.exception.is_none(),"{}",error.message);assert_eq!(r.collection(id,Kind::Set).unwrap().ordered.len(),1);assert!(r.transient_registration_is_empty());r.limits.heap.retained_values=retained;r.begin_job();let Value::Bool(out)=r.set_predicate(id,&other,method,&mut NoHost).unwrap() else{panic!("result")};assert_eq!(out,method!="isDisjointFrom");
    }}
}

#[test]
fn set_predicates_fatal_next_callback_keeps_prior_effects_without_cleanup(){
    let mut r=Runtime::for_test();r.execute("var pr=new Set([1]),pPublished,pClosed=0;var po={size:0,has:function(){},keys:function(){return {next:function(){pPublished={kept:7};while(true){}},return:function(){pClosed++;return {};}};}};pr.isSupersetOf(new Set());",&mut NoHost).unwrap();let steps=r.limits.steps;r.limits.steps=2048;r.begin_job();let error=r.execute("pr.isSupersetOf(po);",&mut NoHost).unwrap_err();assert!(error.contains("step")||error.contains("Step"),"{error}");assert!(error.contains("2048"),"{error}");assert!(r.transient_registration_is_empty());r.limits.steps=steps;r.begin_job();r.execute("if(pClosed||pPublished.kept!==7||!pr.isSupersetOf(new Set([1])))throw 'fatal recovery';",&mut NoHost).unwrap();
}
