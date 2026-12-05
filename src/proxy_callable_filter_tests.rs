//! Original Object name/Symbol filtering witnesses for callable ownKeys traps.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected host read") }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected host write") }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected host call") }
}
fn check(source: &str) {
    let mut r=Runtime::for_test();r.execute(source,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
#[test]
fn proxy_callable_filter_exact_order_raw_symbols_and_live_method_once() { check(r#"
var raw=String.fromCharCode(0xD800),s=Symbol('same'),other=Symbol('same'),target={},gets=0,calls=0,reads=0,handler={get ownKeys(){gets++;return function(t){calls++;if(t!==target||this!==handler)throw 'receiver';return [s,'9',other,raw,'2'];};},getOwnPropertyDescriptor:function(){throw 'descriptor';},get:function(){throw 'value';}},p=new Proxy(target,handler);
var names=Object.getOwnPropertyNames(p),symbols=Object.getOwnPropertySymbols(p);if(names.length!==3||names[0]!=='9'||names[1]!==raw||names[2]!=='2'||symbols.length!==2||symbols[0]!==s||symbols[1]!==other||gets!==2||calls!==2||reads)throw 'filtered order';
names[0]='changed';if(Object.getOwnPropertyNames(p)[0]!=='9')throw 'independent';
"#); }
#[test]
fn proxy_callable_filter_validates_both_key_kinds_before_filtering() { check(r#"
var s=Symbol(),list,p=new Proxy({},{ownKeys:function(){return list;}}),later=0;
for(var query of [Object.getOwnPropertyNames,Object.getOwnPropertySymbols]){
list={length:3,0:s,1:s,get 2(){later++;return 'x';}};var caught;try{query(p);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'duplicate symbol';
list=['x','x'];caught=undefined;try{query(p);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'duplicate string';
list=[7];caught=undefined;try{query(p);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'invalid entry';
}if(later!==2)throw 'complete conversion';
"#); }
#[test]
fn proxy_callable_filter_checks_protected_keys_even_when_filtered_out() { check(r#"
var s=Symbol(),target={},list=[],p=new Proxy(target,{ownKeys:function(){return list;}});Object.defineProperty(target,s,{value:1});Object.defineProperty(target,'fixed',{value:2});
var caught;list=['fixed'];try{Object.getOwnPropertyNames(p);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'hidden symbol invariant';
list=[s];caught=undefined;try{Object.getOwnPropertySymbols(p);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'hidden string invariant';
Object.preventExtensions(target);list=['fixed',s,'extra'];caught=undefined;try{Object.getOwnPropertySymbols(p);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'filtered extra';
list=[s,'fixed'];if(Object.getOwnPropertyNames(p)[0]!=='fixed'||Object.getOwnPropertySymbols(p)[0]!==s)throw 'closed success';
"#); }
#[test]
fn proxy_callable_filter_abrupt_identity_and_output_setter_immunity() { check(r#"
var marker={},list={length:1,get 0(){throw marker;}},p=new Proxy({},{ownKeys:function(){return list;}}),s=Symbol(),sets=0;
for(var query of [Object.getOwnPropertyNames,Object.getOwnPropertySymbols]){var caught;try{query(p);}catch(e){caught=e;}if(caught!==marker)throw 'identity';}
list=[s,'x'];Object.defineProperty(Array.prototype,'0',{configurable:true,set:function(){sets++;throw 'setter';}});
try{var a=Object.getOwnPropertyNames(p),b=Object.getOwnPropertySymbols(p);if(a[0]!=='x'||b[0]!==s||sets||!Object.hasOwn(a,'0')||!Object.hasOwn(b,'0'))throw 'own output';}finally{delete Array.prototype[0];}
"#); }
