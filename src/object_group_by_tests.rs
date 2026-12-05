//! Original property-key grouping, ordering and refusal witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _:u32, _:&str)->Result<Value,String>{Err("No native reads".into())}
    fn set(&mut self, _:u32, _:&str, _:Value)->Result<(),String>{Err("No native writes".into())}
    fn call(&mut self, _:u32, _:&str, _:&[Value])->Result<Value,String>{Err("No native calls".into())}
}
fn succeeds(s:&str){Runtime::for_test().execute(s,&mut NoHost).unwrap();}

#[test]
fn object_group_by_metadata_generic_call_null_prototype_and_data_descriptors(){succeeds(r#"
var f=Object.groupBy,d=Object.getOwnPropertyDescriptor(Object,'groupBy');if(f.name!=='groupBy'||f.length!==2||!d.writable||d.enumerable||!d.configurable||Object.hasOwn(f,'prototype'))throw 'metadata';var empty=f.call(null,[],function(){throw 'empty';});if(Object.getPrototypeOf(empty)!==null||Reflect.ownKeys(empty).length)throw 'empty';var result=f.call({},['__proto__','constructor','toString'],function(v){return v;});if(Object.getPrototypeOf(result)!==null)throw 'null prototype';for(var key of ['__proto__','constructor','toString']){var d=Object.getOwnPropertyDescriptor(result,key);if(!d.writable||!d.enumerable||!d.configurable||!Array.isArray(d.value)||d.value[0]!==key||d.value.length!==1)throw 'own data group';}var caught;try{new f([],function(){});}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'constructor';
"#);}

#[test]
fn object_group_by_independent_partition_oracle_iterables_and_holes(){succeeds(r#"
var input=[];for(var value=-64;value<=64;value++)input.push(value);var groups=Object.groupBy(input,function(v,i){'use strict';if(this!==undefined||arguments.length!==2||input[i]!==v)throw 'callback arguments';return (v%7+7)%7;});var total=0;for(var key=0;key<7;key++){var expected=[];for(var v=-64;v<=64;v++)if((v%7+7)%7===key)expected.push(v);if(groups[key].join(',')!==expected.join(','))throw 'partition/order';total+=groups[key].length;}if(total!==129)throw 'lost elements';var chars=Object.groupBy('A😀B',function(v){return v.length;});if(chars[1].join('')!=='AB'||chars[2][0]!=='😀')throw 'String iterator';var set=Object.groupBy(new Set([2,1,2,3]),function(){return 'all';});if(set.all.join(',')!=='2,1,3')throw 'Set iterator';var sparse=Array(3);sparse[1]=7;var holes=Object.groupBy(sparse,function(v){return typeof v;});if(holes.undefined.length!==2||!Object.hasOwn(holes.undefined,'0')||holes.number[0]!==7)throw 'iterator holes';
"#);}

#[test]
fn object_group_by_symbols_exact_utf16_canonical_keys_zero_and_property_order(){succeeds(r#"
var a=Symbol('same'),b=Symbol('same'),keys=[a,b,'\ud800','\ufffd','\ud800','😀','\ud83d\ude00',-0,0,'10','2','a'],g=Object.groupBy(keys,function(v){return v;});if(g[a].length!==1||g[b].length!==1||g['\ud800'].length!==2||g['\ufffd'].length!==1||g['😀'].length!==2||g[0].length!==2)throw 'key identity';if(Object.getOwnPropertySymbols(g)[0]!==a||Object.getOwnPropertySymbols(g)[1]!==b)throw 'symbol order';var names=Object.getOwnPropertyNames(g);if(names[0]!=='0'||names[1]!=='2'||names[2]!=='10'||names[3]!=='\ud800'||names[4]!=='\ufffd'||names[5]!=='😀'||names[6]!=='a')throw 'property order';var calls=0,key={[Symbol.toPrimitive]:function(h){if(h!=='string')throw 'hint';calls++;return a;}},wrapped=Object.groupBy([4,5],function(){return key;});if(calls!==2||wrapped[a].join(',')!=='4,5')throw 'key conversion';
"#);}

#[test]
fn object_group_by_validation_precedes_iterator_getter_and_caches_next(){succeeds(r#"
var f=Object.groupBy,gets=0,source={get [Symbol.iterator](){gets++;throw 'iterator';}};for(var cb of [undefined,null,3,{},Symbol()]){var caught;try{f(source,cb);}catch(e){caught=e;}if(!(caught instanceof TypeError)||gets)throw 'callback before iterator';}for(var items of [null,undefined]){var caught;try{f(items,function(){throw 'callback';});}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'null items';}
var log='',index=0,it={get next(){log+='n';return function(){log+='s';Object.defineProperty(it,'next',{value:function(){throw 'changed next';},configurable:true});return index<2?{get done(){log+='d';return false;},get value(){log+='v';return ++index;}}:{get done(){log+='d';return true;},get value(){throw 'unused value';}};};},return:function(){throw 'normal close';}},source={get [Symbol.iterator](){log+='g';return function(){log+='i';return it;};}},g=f(source,function(v,i){log+='c'+i;return {toString:function(){log+='k';return 'all';}};});if(g.all.join(',')!=='1,2'||log!=='ginsdvc0ksdvc1ksd')throw 'order/cached next';
"#);}

#[test]
fn object_group_by_callback_mutation_captured_native_and_reentrancy(){succeeds(r#"
var f=Object.groupBy,input=[1,2],log='',g=f(input,function(v,i){log+='c'+i;if(i===0){input[0]=9;input.push(3);Object.groupBy=function(){throw 'replacement';};var inner=f([4,5],function(){return 'inner';});if(inner.inner.join(',')!=='4,5')throw 'nested';}return {[Symbol.toPrimitive]:function(h){log+='k'+i;if(h!=='string')throw 'hint';return i===1?'second':'rest';}};});if(g.rest.join(',')!=='1,3'||g.second[0]!==2||input[0]!==9||log!=='c0k0c1k1c2k2')throw 'live input/captured values';Object.groupBy=f;
"#);}

#[test]
fn object_group_by_callback_key_and_next_errors_preserve_identity_and_close_rules(){succeeds(r#"
var f=Object.groupBy,marker=new TypeError('author'),closeError=new TypeError('close');for(var stage of ['callback','key','next','done','value']){var closed=0,it={next:function(){if(stage==='next')throw marker;return {get done(){if(stage==='done')throw marker;return false;},get value(){if(stage==='value')throw marker;return 7;}};},return:function(){closed++;throw closeError;}},caught;try{f({[Symbol.iterator]:function(){return it;}},function(){if(stage==='callback')throw marker;return {toString:function(){throw marker;}};});}catch(e){caught=e;}if(caught!==marker||closed!==(stage==='callback'||stage==='key'?1:0))throw 'close/identity';}
"#);}

#[test]
fn object_group_by_own_arrays_ignore_prototype_setters_push_species_and_constructor(){succeeds(r#"
var f=Object.groupBy,saved=Array,push=Array.prototype.push,calls=0;Object.defineProperty(Array.prototype,'0',{set:function(){calls++;throw 'array setter';},configurable:true});Object.defineProperty(Object.prototype,'bucket',{set:function(){calls++;throw 'object setter';},configurable:true});Array.prototype.push=function(){throw 'push';};Array=function(){throw 'constructor';};var g=f([2,3],function(){return 'bucket';});Array=saved;Array.prototype.push=push;delete Array.prototype[0];delete Object.prototype.bucket;if(calls||!Array.isArray(g.bucket)||g.bucket.join(',')!=='2,3'||Object.getPrototypeOf(g)!==null)throw 'own arrays';
"#);}

#[test]
fn object_group_by_resource_refusal_preserves_author_effects_and_recovers(){
    let mut r=Runtime::for_test();
    r.execute("var groupCalls=0,groupClosed=0,groupPublished;var groupIndex=0,groupIterator={next:function(){return groupIndex<3?{value:++groupIndex,done:false}:{done:true};},return:function(){groupClosed++;return {};}};var groupSource={[Symbol.iterator]:function(){return groupIterator;}};",&mut NoHost).unwrap();
    let cap=r.limits.heap.array_length;r.limits.heap.array_length=1;
    let error=r.execute("Object.groupBy(groupSource,function(v){groupCalls++;groupPublished={kept:v};return 'one';});",&mut NoHost).unwrap_err();
    assert!(error.contains("Array")&&error.contains("limit"),"{error}");
    assert!(r.transient_registration_is_empty());r.limits.heap.array_length=cap;
    r.execute("if(groupCalls!==2||groupClosed!==0||groupPublished.kept!==2)throw 'prior effects/fatal no close';if(Object.groupBy([4,5],function(){return 'fresh';}).fresh.join(',')!=='4,5')throw 'recovery';",&mut NoHost).unwrap();
}
