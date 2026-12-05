//! Array construction retains array-exotic storage with a constructor-selected prototype.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected native read") }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected native write") }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected native call") }
}

#[test]
fn reflect_array_construct_custom_prototype_brand_holes_and_bound_target() {
    Runtime::for_test().execute(r#"
function Other(){}var p=Other.prototype,a=Reflect.construct(Array,[17,23],Other);
if(!Array.isArray(a)||Object.getPrototypeOf(a)!==p||a.length!==2||a[0]!==17||a[1]!==23)throw 'native array';
var d=Object.getOwnPropertyDescriptor(a,'length'),v=Object.getOwnPropertyDescriptor(a,'0');if(!d.writable||d.enumerable||d.configurable||!v.writable||!v.enumerable||!v.configurable)throw 'descriptors';
a.length=1;if(a.length!==1||Object.hasOwn(a,'1'))throw 'array truncation';
var holes=Reflect.construct(Array,[3],Other);if(!Array.isArray(holes)||holes.length!==3||Object.hasOwn(holes,'0')||Object.getPrototypeOf(holes)!==p)throw 'holes';
var bound=Array.bind(null,31),b=Reflect.construct(bound,[37],Other);if(!Array.isArray(b)||b.length!==2||b[0]!==31||b[1]!==37||Object.getPrototypeOf(b)!==p)throw 'bound target';
var empty=Reflect.construct(Array,[],Other);if(!Array.isArray(empty)||empty.length||Object.getPrototypeOf(empty)!==p)throw 'empty';
if(Array(2).length!==2||new Array('x')[0]!=='x'||Reflect.construct(Array,[41,43])[1]!==43)throw 'default construction';
"#, &mut NoHost).unwrap();
}

#[test]
fn reflect_array_construct_prototype_order_abrupt_identity_and_numeric_length() {
    let mut runtime=Runtime::for_test();runtime.execute(r#"
var log='',marker={},p={},N=(function(){}).bind(null),list={get length(){log+='l';return 1;},get 0(){log+='0';return -1;}};
Object.defineProperty(N,'prototype',{configurable:true,get:function(){log+='p';return p;}});
var caught;try{Reflect.construct(Array,list,N);}catch(e){caught=e;}if(!(caught instanceof RangeError)||log!=='l0p')throw 'prototype before length validation';
Object.defineProperty(N,'prototype',{get:function(){throw marker;}});caught=undefined;try{Reflect.construct(Array,[-1],N);}catch(e){caught=e;}if(caught!==marker)throw 'prototype abrupt identity';
function Other(){}for(var n of [-1,1.5,NaN,Infinity,4294967296]){caught=undefined;try{Reflect.construct(Array,[n],Other);}catch(e){caught=e;}if(!(caught instanceof RangeError))throw 'numeric range';}
var z=Reflect.construct(Array,[-0],Other);if(z.length!==0||1/z.length!==Infinity)throw 'negative zero';
var conversions=0,item={valueOf:function(){conversions++;return 2;}};var a=Reflect.construct(Array,[item],Other);if(a.length!==1||a[0]!==item||conversions)throw 'non-number is an element';
"#,&mut NoHost).unwrap();assert!(runtime.transient_registration_is_empty());
}

#[test]
fn reflect_array_construct_creates_own_elements_without_inherited_setters() {
    Runtime::for_test().execute(r#"
var calls=0,p={};Object.defineProperty(p,'0',{set:function(){calls++;throw 'inherited setter';}});Object.defineProperty(p,'1',{value:99,writable:false});
function Other(){}Other.prototype=p;var a=Reflect.construct(Array,[17,23],Other);
if(calls||!Object.hasOwn(a,'0')||!Object.hasOwn(a,'1')||a[0]!==17||a[1]!==23||a.length!==2||!Array.isArray(a))throw 'own data entries';
"#,&mut NoHost).unwrap();
}

#[test]
fn reflect_array_construct_length_resource_refusal_restores_fresh_job() {
    let mut runtime=Runtime::for_test();runtime.execute("var reads=0,N=(function(){}).bind(null);Object.defineProperty(N,'prototype',{get:function(){reads++;return {};}});",&mut NoHost).unwrap();runtime.limits.heap.array_length=8;
    let error=runtime.execute("Reflect.construct(Array,[9],N);",&mut NoHost).unwrap_err();assert!(error.contains("Array length limit"),"{error}");assert!(runtime.transient_registration_is_empty());runtime.begin_job();runtime.execute("if(reads!==1||Reflect.construct(Array,[2],N).length!==2||reads!==2)throw 'fresh recovery';",&mut NoHost).unwrap();assert!(runtime.transient_registration_is_empty());
}
