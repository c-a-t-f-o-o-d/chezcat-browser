//! Original callable Proxy definition trap identity and invariant witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _:u32, _:&str)->Result<Value,String>{panic!("unexpected native read")}
    fn set(&mut self, _:u32, _:&str, _:Value)->Result<(),String>{panic!("unexpected native write")}
    fn call(&mut self, _:u32, _:&str, _:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
fn check(source:&str){let mut runtime=Runtime::for_test();runtime.execute(source,&mut NoHost).unwrap();assert!(runtime.transient_registration_is_empty());}

#[test]
fn proxy_define_trap_exact_receiver_sparse_descriptor_and_boolean_result() {
    check(r#"
var target={},seen,handler={defineProperty:function(t,k,d){if(this!==handler||t!==target||k!=='x'||arguments.length!==3)throw 'trap receiver';seen=d;return {}; }},proxy=new Proxy(target,handler),value={};
if(Object.defineProperty(proxy,'x',{value:value,writable:true})!==proxy||seen.value!==value||seen.writable!==true||Object.hasOwn(seen,'enumerable')||Object.hasOwn(seen,'configurable')||Object.hasOwn(target,'x'))throw 'descriptor fields or trap result';
if(Object.getPrototypeOf(seen)!==Object.prototype||Object.getOwnPropertyDescriptor(seen,'value').writable!==true)throw 'ordinary descriptor';
handler.defineProperty=function(){return 0;};if(Reflect.defineProperty(proxy,'y',{value:1})!==false)throw 'Reflect false';var caught;try{Object.defineProperty(proxy,'y',{value:1});}catch(e){caught=e;}if(!(caught instanceof TypeError)||Object.hasOwn(target,'y'))throw 'Object false';
"#);
}
