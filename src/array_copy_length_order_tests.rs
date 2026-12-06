//! Original copying-method length, conversion and actual output-capacity witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected host read") }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected host write") }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected host call") }
}
fn succeeds(source: &str) {
    let mut r = Runtime::for_test();
    r.execute(source, &mut NoHost).unwrap();
    assert!(r.transient_registration_is_empty());
}
#[test]
fn array_copy_length_order_huge_splice_can_have_small_dense_output() {
    succeeds(r#"
var n=9007199254740991,events=[],raw={},source={};
Object.defineProperty(source,'length',{get:function(){events.push('length');return {valueOf:function(){events.push('length value');return n;}};}});
Object.defineProperty(source,'0',{get:function(){throw 'removed read';}});
Object.defineProperty(source,'9007199254740990',{get:function(){events.push('tail');return raw;}});
Object.defineProperty(source,'constructor',{get:function(){throw 'species';}});
var result=Array.prototype.toSpliced.call(source,{valueOf:function(){events.push('start');return 0;}},{valueOf:function(){events.push('skip');return n-1;}},'first');
if(result.length!==2||result[0]!=='first'||result[1]!==raw||events.join(',')!=='length,length value,start,skip,tail')throw 'large retained tail';
result=Array.prototype.toSpliced.call(source,0);if(result.length!==0)throw 'omitted skip';
result=Array.prototype.toSpliced.call({length:Infinity},0,Infinity,raw);if(result.length!==1||result[0]!==raw)throw 'clamped infinite length';
result=Array.prototype.toSpliced.call({length:4294967295},0,Infinity);if(result.length!==0)throw 'large ordinary source';
"#);
}
#[test]
fn array_copy_length_order_coercion_and_language_errors_before_output_guard() {
    succeeds(r#"
var n=9007199254740991,marker={},source={length:n},caught;
for(var method of ['with','toSpliced']){
 caught=undefined;try{Array.prototype[method].call(source,{valueOf:function(){throw marker;}},0);}catch(e){caught=e;}if(caught!==marker)throw 'index abrupt before capacity';
 caught=undefined;try{Array.prototype[method].call(source,Symbol('index'),0);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'index symbol before capacity';
}
for(var index of [Infinity,-Infinity,n,-n-1]){caught=undefined;try{Array.prototype.with.call(source,index,0);}catch(e){caught=e;}if(!(caught instanceof RangeError))throw 'range before capacity';}
caught=undefined;try{Array.prototype.toSpliced.call(source,0,{valueOf:function(){throw marker;}});}catch(e){caught=e;}if(caught!==marker)throw 'skip abrupt before capacity';
caught=undefined;try{Array.prototype.toSpliced.call(source,0,0,1);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'maximum safe output';
"#);
}
#[test]
fn array_copy_length_order_live_getters_capture_length_and_skip_replacement() {
    succeeds(r#"
var source={length:3,2:'old tail'},events=[],raw={};
Object.defineProperty(source,'0',{get:function(){events.push('0');source[2]='live tail';source.length=1;return raw;}});
Object.defineProperty(source,'1',{get:function(){throw 'replaced read';}});
var result=Array.prototype.with.call(source,{valueOf:function(){events.push('index');return 1;}},'replacement');
if(result.length!==3||result[0]!==raw||result[1]!=='replacement'||result[2]!=='live tail'||events.join(',')!=='index,0')throw 'captured with length';
source={length:3,2:'tail'};events=[];Object.defineProperty(source,'0',{get:function(){events.push('0');source[2]='updated';source.length=1;return raw;}});Object.defineProperty(source,'1',{get:function(){throw 'removed read';}});
result=Array.prototype.toSpliced.call(source,1,1,'new');if(result.length!==3||result[0]!==raw||result[1]!=='new'||result[2]!=='updated'||events.join(',')!=='0')throw 'captured splice length';
"#);
}
#[test]
fn array_copy_length_order_arrays_and_objects_dense_data_without_species() {
    succeeds(r#"
for(var source of [[],{}]){
 source.length=3;source[2]='\ud800';Object.setPrototypeOf(source,{1:'inherited'});
 Object.defineProperty(source,'constructor',{get:function(){throw 'species';}});
 Object.defineProperty(Array.prototype,'0',{configurable:true,set:function(){throw 'inherited setter';}});
 var a=Array.prototype.with.call(source,2,'new'),b=Array.prototype.toSpliced.call(source,2,1,'new');
 delete Array.prototype[0];
 for(var result of [a,b]){if(result===source||!Array.isArray(result)||result.length!==3||result[0]!==undefined||result[1]!=='inherited'||result[2]!=='new')throw 'dense copy';for(var i=0;i<3;i++){var d=Object.getOwnPropertyDescriptor(result,''+i);if(!d||!d.writable||!d.enumerable||!d.configurable)throw 'data descriptor';}}
 if(source[2].charCodeAt(0)!==55296||Object.hasOwn(source,'0')||Object.hasOwn(source,'1')||source.length!==3)throw 'source untouched';
}
"#);
}
#[test]
fn array_copy_length_order_actual_capacity_refusal_after_conversion_and_recovery() {
    for method in ["with", "toSpliced"] {
        let mut r=Runtime::for_test();
        r.execute("var calls=0,reads=0,source={length:3};Object.defineProperty(source,'0',{get:function(){reads++;return 1;}});var index={valueOf:function(){calls++;return 1;}};", &mut NoHost).unwrap();
        let capacity=r.limits.heap.array_length;r.limits.heap.array_length=2;r.begin_job();
        let source=format!("Array.prototype.{method}.call(source,index,0);");
        let error=r.execute(&source,&mut NoHost).unwrap_err();
        assert!(error.contains("Array-like length limit"),"{error}");
        assert!(r.transient_registration_is_empty());
        r.limits.heap.array_length=capacity;r.begin_job();
        r.execute("if(calls!==1||reads!==0)throw 'conversion before allocation, no indexed reads';",&mut NoHost).unwrap();
        r.execute(&source,&mut NoHost).unwrap();
        r.execute("if(calls!==2||reads!==1)throw 'restored capacity permits real copied Get';",&mut NoHost).unwrap();
        assert!(r.transient_registration_is_empty());
    }
}
#[test]
fn array_copy_length_order_callee_realm_arrays_and_errors_restore_caller() {
    let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();
    for (name,key) in [("ChildWith","with"),("ChildSpliced","toSpliced")] {
        let value=r.with_intrinsic_realm(Some(realm),|r|{let a=r.binding_value(r.global_environment,"Array")?;let p=r.read_property(&a,"prototype",&mut NoHost)?;r.read_property(&p,key,&mut NoHost)}).unwrap();
        r.define_global(name,value).unwrap();
    }
    for name in ["Array","RangeError","TypeError"] {
        let value=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,name)).unwrap();r.define_global(&format!("Child{name}"),value).unwrap();
    }
    r.execute(r#"
var source={length:9007199254740991},events=0,marker={},index={valueOf:function(){events++;if(Object.getPrototypeOf([])!==Array.prototype)throw 'caller coercion';return 0;}};
var a=ChildSpliced.call(source,index,Infinity,'new');if(a.length!==1||a[0]!=='new'||Object.getPrototypeOf(a)!==ChildArray.prototype||events!==1)throw 'callee array';
var caught;try{ChildWith.call(source,Infinity,0);}catch(e){caught=e;}if(!(caught instanceof ChildRangeError))throw 'callee range';
caught=undefined;try{ChildSpliced.call(source,0,0,1);}catch(e){caught=e;}if(!(caught instanceof ChildTypeError))throw 'callee maximum';
for(var method of [ChildWith,ChildSpliced]){caught=undefined;try{method.call({length:4294967296},0,0);}catch(e){caught=e;}if(!(caught instanceof ChildRangeError))throw 'callee ArrayCreate maximum';}
if(Object.getPrototypeOf([])!==Array.prototype)throw 'restore';
"#,&mut NoHost).unwrap();
    assert_eq!(r.active_realm,None);assert!(r.transient_registration_is_empty());
}

#[test]
fn array_copy_length_order_array_create_maximum_before_heap_guard() {
    succeeds(r#"
for(var n of [4294967296,9007199254740991]){
 for(var receiver of [{length:n},new Proxy({length:n},{})]){
  var events=[],caught=undefined;
  var index={valueOf:function(){events.push('index');return 0;}};
  try{Array.prototype.with.call(receiver,index,'new');}catch(e){caught=e;}
  if(!(caught instanceof RangeError)||events.join(',')!=='index')throw 'with ArrayCreate maximum';
  events=[];caught=undefined;
  try{Array.prototype.toSpliced.call(receiver,index,{valueOf:function(){events.push('skip');return 0;}});}catch(e){caught=e;}
  if(!(caught instanceof RangeError)||events.join(',')!=='index,skip')throw 'splice ArrayCreate maximum';
 }
}

var caught=undefined;try{Array.prototype.toSpliced.call({length:4294967295},0,0,'extra');}catch(e){caught=e;}if(!(caught instanceof RangeError))throw 'insertion crosses ArrayCreate maximum';
"#);
    for method in ["with","toSpliced"] {
        let mut r=Runtime::for_test();r.begin_job();
        let error=r.execute(&format!("Array.prototype.{method}.call({{length:4294967295}},0,0);"),&mut NoHost).unwrap_err();
        assert!(error.contains("Array-like length limit"),"{error}");
        assert!(r.transient_registration_is_empty());
        r.begin_job();r.execute("if(Array.prototype.toSpliced.call({length:4294967296},0,Infinity).length!==0)throw 'fresh small result';",&mut NoHost).unwrap();
    }
}

#[test]
fn array_copy_creation_reverse_sorted_array_maximum_before_implementation_guard() {
    succeeds(r#"
for(var method of ['toReversed','toSorted']){
 for(var n of [4294967296,9007199254740991,Infinity]){
  var calls=0,source={};Object.defineProperty(source,'length',{get:function(){calls++;return n;}});
  var caught=undefined;try{Array.prototype[method].call(source);}catch(e){caught=e;}if(!(caught instanceof RangeError)||calls!==1)throw 'ordinary ArrayCreate maximum';
 }
}
var calls=0,source={};Object.defineProperty(source,'length',{get:function(){calls++;throw 'length';}});var caught=undefined;try{Array.prototype.toSorted.call(source,7);}catch(e){caught=e;}if(!(caught instanceof TypeError)||calls)throw 'comparator before length';
"#);
    for method in ["toReversed","toSorted"] {
        let mut r=Runtime::for_test();r.begin_job();
        let error=r.execute(&format!("Array.prototype.{method}.call({{length:4294967295}});"),&mut NoHost).unwrap_err();assert!(error.contains("Array-like length limit"),"{error}");assert!(r.transient_registration_is_empty());
        r.begin_job();r.execute(&format!("var source=['b',,'a'],a=source.{method}();if(a.length!==3||!Object.hasOwn(a,'1')||source.length!==3||Object.hasOwn(source,'1'))throw 'fresh dense Array';"),&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
    }
}
