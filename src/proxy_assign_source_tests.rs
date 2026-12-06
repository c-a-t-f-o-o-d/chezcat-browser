//! Original Proxy source assignment composition witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected host read") }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected host write") }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected host call") }
}

#[test]
fn proxy_assign_source_exact_string_symbol_values_and_original_receiver() {
    let mut r=Runtime::for_test();r.execute(r#"
var raw=String.fromCharCode(0xD800),s=Symbol(),marker={},reads=0,target={};target[2]=marker;target[raw]=s;target[s]=marker;Object.defineProperty(target,'hidden',{get:function(){throw 'hidden';}});Object.defineProperty(target,'accessor',{enumerable:true,get:function(){reads++;return this===proxy;}});var proxy=new Proxy(target,{ownKeys:null,getOwnPropertyDescriptor:null}),out={};if(Object.assign(out,proxy)!==out||out[2]!==marker||out[raw]!==s||out[s]!==marker||out.accessor!==true||reads!==1||Object.hasOwn(out,'hidden'))throw 'copy identities';var keys=Reflect.ownKeys(out);if(keys.length!==4||keys[0]!=='2'||keys[1]!==raw||keys[2]!=='accessor'||keys[3]!==s)throw 'copy order';
"#,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_assign_source_live_target_setter_changes_later_descriptors_and_values() {
    let mut r=Runtime::for_test();r.execute(r#"
var s=Symbol(),added=Symbol(),own=0,desc=0,gets=0,sets=0,target={a:1,b:2,c:3};target[s]=4;var handler={get ownKeys(){own++;if(this!==handler)throw 'own receiver';return null;},get getOwnPropertyDescriptor(){desc++;return undefined;},get:function(t,k,r){gets++;if(this!==handler||t!==target||r!==proxy)throw 'get inputs';return Reflect.get(t,k,r);}},proxy=new Proxy(target,handler),out={};Object.defineProperty(out,'a',{set:function(v){if(this!==out||v!==1)throw 'setter';sets++;delete target.b;target.c=17;target[s]=19;target.later=23;target[added]=29;}});Object.assign(out,proxy);if(own!==1||desc!==4||gets!==3||sets!==1||Object.hasOwn(out,'b')||out.c!==17||out[s]!==19||Object.hasOwn(out,'later')||Object.hasOwn(out,added))throw 'live snapshot';
"#,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_assign_source_later_abrupt_preserves_partial_writes_and_strict_state() {
    let mut r=Runtime::for_test();r.execute(r#"
var marker={},target={a:1,b:2},proxy=new Proxy(target,{get:function(t,k,r){if(k==='b')throw marker;return Reflect.get(t,k,r);}}),out={},caught;try{Object.assign(out,proxy);}catch(e){caught=e;}if(caught!==marker||out.a!==1||Object.hasOwn(out,'b'))throw 'partial source failure';var fixed={};Object.defineProperty(fixed,'b',{value:8});try{Object.assign(fixed,new Proxy({a:3,b:4},{}));}catch(e){caught=e;}if(!(caught instanceof TypeError)||fixed.a!==3||fixed.b!==8)throw 'throw true';fixed.b=9;if(fixed.b!==8)throw 'sloppy restored';
"#,&mut NoHost).unwrap();assert!(!r.strict);assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_assign_source_symbol_setter_abrupt_keeps_prior_copy_and_restores_strictness() {
    let mut r=Runtime::for_test();r.execute(r#"
var s=Symbol(),marker={},source={x:1};source[s]=2;var out={},caught;Object.defineProperty(out,s,{set:function(v){if(this!==out||v!==2)throw 'symbol setter inputs';throw marker;}});try{Object.assign(out,new Proxy(source,{}));}catch(e){caught=e;}if(caught!==marker||out.x!==1)throw 'symbol setter abrupt';var fixed={};Object.defineProperty(fixed,'x',{value:1});fixed.x=3;if(fixed.x!==1)throw 'strict restored';
"#,&mut NoHost).unwrap();assert!(!r.strict);assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_assign_source_callable_enumeration_guards_and_noncallable_recovery() {
    let mut r=Runtime::for_test();r.execute("var calls=0,gets=0,out={},target={x:7},handler={ownKeys:function(){calls++;return [];},get:function(t,k,r){gets++;return Reflect.get(t,k,r);}},proxy=new Proxy(target,handler);",&mut NoHost).unwrap();
    r.execute("if(Object.assign(out,proxy)!==out||calls!==1||gets||Object.hasOwn(out,'x'))throw 'empty callable snapshot';calls=0;",&mut NoHost).unwrap();
    for (setup,guard) in [("handler.ownKeys=null;handler.getOwnPropertyDescriptor=function(){calls++;throw 'descriptor callback marker';};","Uncaught exception: descriptor callback marker")] {
        r.begin_job();r.execute(setup,&mut NoHost).unwrap();let e=r.execute("Object.assign(out,proxy);",&mut NoHost).unwrap_err();assert!(e.contains(guard),"{e}");assert!(r.transient_registration_is_empty());
    }
    r.begin_job();r.execute("if(calls!==1||gets||Object.hasOwn(out,'x'))throw 'guard callbacks';handler.getOwnPropertyDescriptor=7;var caught;try{Object.assign(out,proxy);}catch(e){caught=e;}if(!(caught instanceof TypeError)||gets)throw 'noncallable';handler.getOwnPropertyDescriptor=null;Object.assign(out,proxy);if(out.x!==7||gets!==1)throw 'recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_assign_source_combined_quota_depth_and_root_recovery() {
    let mut r=Runtime::for_test();let proxy=r.execute("var s=Symbol(),desc=0,gets=0,target={x:1};target[s]=2;var proxy=new Proxy(target,{ownKeys:null,get getOwnPropertyDescriptor(){desc++;return null;},get:function(t,k,r){gets++;return Reflect.get(t,k,r);}});proxy;",&mut NoHost).unwrap();let out=Value::Object(r.new_object(None).unwrap());
    r.begin_job();r.call_depth=MAX_CALL_DEPTH-1;let e=r.object_static("assign",&[out.clone(),proxy.clone()],&mut NoHost).unwrap_err();assert!(e.message.contains("Proxy operation call limit"),"{}",e.message);assert_eq!(r.call_depth,MAX_CALL_DEPTH-1);assert!(r.transient_registration_is_empty());r.call_depth=0;
    r.begin_job();let limit=r.limits.heap.object_properties;r.limits.heap.object_properties=1;let e=r.object_static("assign",&[out,proxy],&mut NoHost).unwrap_err();assert!(e.exception.is_none(),"{}",e.message);assert_eq!(r.call_depth,0);assert_eq!(r.transient_roots.owned_call_depth,0);assert!(r.transient_registration_is_empty());r.limits.heap.object_properties=limit;
    r.begin_job();r.execute("if(desc||gets)throw 'refusal callbacks';var out=Object.assign({},proxy);if(out.x!==1||out[s]!==2||desc!==2||gets!==2)throw 'fresh recovery';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
