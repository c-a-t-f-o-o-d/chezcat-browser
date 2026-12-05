//! Original identity-key grouping and native storage witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self,_:u32,_:&str)->Result<Value,String>{Err("No native reads".into())}
    fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{Err("No native writes".into())}
    fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{Err("No native calls".into())}
}
fn succeeds(s:&str){Runtime::for_test().execute(s,&mut NoHost).unwrap();}

#[test]
fn map_group_by_metadata_generic_empty_and_genuine_map_arrays(){succeeds(r#"
var f=Map.groupBy,d=Object.getOwnPropertyDescriptor(Map,'groupBy');if(f.name!=='groupBy'||f.length!==2||!d.writable||d.enumerable||!d.configurable||Object.hasOwn(f,'prototype'))throw 'metadata';var empty=f.call(null,[],function(){throw 'empty';});if(!(empty instanceof Map)||Object.getPrototypeOf(empty)!==Map.prototype||empty.size!==0)throw 'empty Map';var g=f.call({},[4,5],function(){return 'all';}),bucket=g.get('all');if(!(g instanceof Map)||g.size!==1||!Array.isArray(bucket)||bucket.join(',')!=='4,5')throw 'genuine output';var caught;try{new f([],function(){});}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'nonconstructor';
"#);}

#[test]
fn map_group_by_independent_integer_partition_and_native_iterable_values(){succeeds(r#"
var source=[];for(var n=-64;n<=64;n++)source.push(n);var groups=Map.groupBy(source,function(v,i){'use strict';if(this!==undefined||arguments.length!==2||v!==source[i])throw 'callback arguments';return (v%7+7)%7;});var count=0;for(var k=0;k<7;k++){var expected=[];for(var n=-64;n<=64;n++)if((n%7+7)%7===k)expected.push(n);if(groups.get(k).join(',')!==expected.join(','))throw 'partition/order';count+=groups.get(k).length;}if(groups.size!==7||count!==129)throw 'partition coverage';var chars=Map.groupBy('A😀B',function(v){return v.length;});if(chars.get(1).join('')!=='AB'||chars.get(2)[0]!=='😀')throw 'String iterator';var holes=Map.groupBy(Array(2),function(v){return v;});if(holes.get(undefined).length!==2||!Object.hasOwn(holes.get(undefined),'0'))throw 'holes';var entries=Map.groupBy(new Map([[2,'b'],[1,'a']]),function(v){return v[0];});if(entries.get(2)[0][1]!=='b'||entries.get(1)[0][1]!=='a')throw 'Map iterable';
"#);}

#[test]
fn map_group_by_identity_nan_zero_symbols_exact_strings_and_insertion_order(){succeeds(r#"
var a={},b={},fn=function(){},s=Symbol('same'),t=Symbol('same'),values=[-0,0,NaN,NaN,a,b,a,fn,fn,s,t,'\ud800','\ufffd','😀','\ud83d\ude00',10,2],g=Map.groupBy(values,function(v){return v;});if(g.size!==12||g.get(0).length!==2||g.get(NaN).length!==2||g.get(a).length!==2||g.get(b).length!==1||g.get(fn).length!==2||g.get(s).length!==1||g.get(t).length!==1||g.get('\ud800').length!==1||g.get('\ufffd').length!==1||g.get('😀').length!==2)throw 'identity groups';var keys=Array.from(g.keys());if(1/keys[0]!==Infinity||!Number.isNaN(keys[1])||keys[2]!==a||keys[3]!==b||keys[4]!==fn||keys[5]!==s||keys[6]!==t||keys[7]!=='\ud800'||keys[8]!=='\ufffd'||keys[9]!=='😀'||keys[10]!==10||keys[11]!==2)throw 'insertion/canonical zero';var calls=0,key={get [Symbol.toPrimitive](){calls++;throw 'coercion';},get toString(){calls++;throw 'coercion';}},sameText={toString:function(){calls++;throw 'coercion';}},separate=Map.groupBy([1,2,3],function(v){return v===2?sameText:key;});if(calls||separate.size!==2||separate.get(key).join(',')!=='1,3'||separate.get(sameText)[0]!==2)throw 'no key coercion';
"#);}

#[test]
fn map_group_by_validation_getter_order_cached_next_and_normal_completion(){succeeds(r#"
var f=Map.groupBy,gets=0,source={get [Symbol.iterator](){gets++;throw 'iterator';}};for(var cb of [undefined,null,3,{},Symbol()]){var caught;try{f(source,cb);}catch(e){caught=e;}if(!(caught instanceof TypeError)||gets)throw 'callback validation before iterator';}for(var item of [null,undefined]){var caught;try{f(item,function(){throw 'callback';});}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'null source';}
var log='',n=0,it={get next(){log+='n';return function(){log+='s';Object.defineProperty(it,'next',{value:function(){throw 'changed next';},configurable:true});return n<2?{get done(){log+='d';return false;},get value(){log+='v';return ++n;}}:{get done(){log+='d';return true;},get value(){throw 'unused done value';}};};},return:function(){throw 'normal close';}},source={get [Symbol.iterator](){log+='g';return function(){log+='i';return it;};}},g=f(source,function(v,i){log+='c'+i;return 'one';});if(g.get('one').join(',')!=='1,2'||log!=='ginsdvc0sdvc1sd')throw 'order/cache';
"#);}

#[test]
fn map_group_by_live_mutation_captured_native_and_nested_calls(){succeeds(r#"
var f=Map.groupBy,input=[1,2],key={},log='',g=f(input,function(v,i){log+='c'+i;if(i===0){input[0]=9;input.push(3);Map.groupBy=function(){throw 'replacement';};var nested=f([4,5],function(){return key;});if(nested.get(key).join(',')!=='4,5')throw 'nested';}return key;});if(g.get(key).join(',')!=='1,2,3'||input[0]!==9||log!=='c0c1c2')throw 'captured original/live input';Map.groupBy=f;
"#);}

#[test]
fn map_group_by_abrupt_callback_and_iterator_close_preserve_original_throw(){succeeds(r#"
var f=Map.groupBy,marker=new TypeError('author'),closeError=new TypeError('close');for(var stage of ['callback','next','done','value']){var closed=0,it={next:function(){if(stage==='next')throw marker;return {get done(){if(stage==='done')throw marker;return false;},get value(){if(stage==='value')throw marker;return 1;}};},return:function(){closed++;throw closeError;}},caught;try{f({[Symbol.iterator]:function(){return it;}},function(){throw marker;});}catch(e){caught=e;}if(caught!==marker||closed!==(stage==='callback'?1:0))throw 'abrupt/close identity';}
"#);}

#[test]
fn map_group_by_intrinsic_map_storage_ignores_author_constructor_get_set_and_species(){succeeds(r#"
var f=Map.groupBy,saved=Map,get=Map.prototype.get,set=Map.prototype.set,push=Array.prototype.push,calls=0;Object.defineProperty(Map.prototype,'get',{get:function(){calls++;throw 'get hook';},configurable:true});Object.defineProperty(Map.prototype,'set',{get:function(){calls++;throw 'set hook';},configurable:true});Object.defineProperty(Map,Symbol.species,{get:function(){calls++;throw 'species';},configurable:true});Array.prototype.push=function(){throw 'push';};Map=function(){throw 'constructor';};var g=f([1,2],function(){return 'all';});Map=saved;Object.defineProperty(Map.prototype,'get',{value:get,writable:true,configurable:true});Object.defineProperty(Map.prototype,'set',{value:set,writable:true,configurable:true});delete Map[Symbol.species];Array.prototype.push=push;if(calls||!(g instanceof Map)||g.get('all').join(',')!=='1,2')throw 'intrinsic storage';
"#);}

#[test]
fn map_group_by_entry_guard_is_fatal_preserves_prior_effects_and_recovers(){
    let mut r=Runtime::for_test();
    r.execute("var mapGroupCalls=0,mapGroupClosed=0,mapGroupPublished;var mapGroupIndex=0,mapGroupIterator={next:function(){return mapGroupIndex<3?{value:++mapGroupIndex,done:false}:{done:true};},return:function(){mapGroupClosed++;return {};}};var mapGroupSource={[Symbol.iterator]:function(){return mapGroupIterator;}};",&mut NoHost).unwrap();
    let cap=r.limits.test_collection_entries;r.limits.test_collection_entries=Some((1,16384));
    let error=r.execute("Map.groupBy(mapGroupSource,function(v){mapGroupCalls++;mapGroupPublished={kept:v};return v;});",&mut NoHost).unwrap_err();
    assert!(error.contains("Collection entry limit"),"{error}");assert!(r.transient_registration_is_empty());r.limits.test_collection_entries=cap;
    r.execute("if(mapGroupCalls!==2||mapGroupClosed!==0||mapGroupPublished.kept!==2)throw 'prior effects/fatal close';if(Map.groupBy([4,5],function(){return 'fresh';}).get('fresh').join(',')!=='4,5')throw 'fresh recovery';",&mut NoHost).unwrap();
}
