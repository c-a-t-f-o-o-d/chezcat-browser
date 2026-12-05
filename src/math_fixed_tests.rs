//! Original fixed-arity Math conversion and recovery witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected native read") }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected native write") }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected native call") }
}
#[test]
fn math_fixed_staging_converts_once_in_order_and_ignores_extra_arguments() {
    let mut r = Runtime::for_test();
    r.execute(r#"
var unary=['abs','acos','acosh','asin','asinh','atan','atanh','cbrt','ceil','clz32','cos','cosh','exp','expm1','floor','fround','f16round','log','log1p','log2','log10','round','sign','sin','sinh','sqrt','tan','tanh','trunc'];
for(var name of unary){
 var calls=0,input={[Symbol.toPrimitive]:function(h){if(h!=='number'||Math.imul(3,4)!==12)throw 'hint/reentry';calls++;return 0;}},poison={valueOf:function(){throw 'extra';}};
 Math[name].call(poison,input,poison,Symbol());if(calls!==1)throw name;
 var missing=Math[name]();if(name==='clz32'?missing!==32:!Number.isNaN(missing))throw 'missing unary';
}
for(var name of ['atan2','pow','imul']){
 var order='',a={[Symbol.toPrimitive]:function(h){if(h!=='number')throw 'hint';order+='a';return NaN;}},b={valueOf:function(){order+='b';return 0;}};
 Math[name](a,b,{valueOf:function(){throw 'extra';}});if(order!=='ab')throw 'conversion order';
 var marker={},caught;order='';try{Math[name]({valueOf:function(){order+='a';throw marker;}},{valueOf:function(){order+='b';return 1;}});}catch(e){caught=e;}
 if(caught!==marker||order!=='a')throw 'first abrupt';
 for(var first of [NaN,0,Infinity]){caught=undefined;try{Math[name](first,{valueOf:function(){throw marker;}});}catch(e){caught=e;}if(caught!==marker)throw 'second abrupt';}
 for(var bad of [Symbol(),BigInt(1)]){caught=undefined;try{Math[name](0,bad);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'numeric restriction';}
}
if(!Object.is(Math.round(-0.5),-0)||!Object.is(Math.ceil(-0.5),-0)||Math.pow(NaN,0)!==1||Math.imul(4294967295,5)!==-5||Math.clz32(0)!==32||!Object.is(Math.atan2(-0,1),-0))throw 'edge';
"#, &mut NoHost).unwrap();
    assert!(r.transient_registration_is_empty());
}
#[test]
fn math_fixed_staging_native_work_step_refusals_and_scalar_accounting() {
    let mut r = Runtime::for_test();
    let bytes = r.value_bytes;
    for name in ["abs", "ceil", "clz32", "f16round", "atan2", "pow", "imul"] {
        r.begin_job();
        let fault = r.math_builtin(name, &[Value::Host(42), Value::Number(1.0)], &mut NoHost).unwrap_err();
        assert!(fault.message.contains("No conversion permission or hook read was granted"), "{}", fault.message);
        assert!(fault.exception.is_none());
        for copy in [true, false] {
            r.begin_job();
            if copy { r.copy_bytes = 0; } else { r.steps = 0; }
            let fault = r.math_builtin(name, &[Value::String("2".into()), Value::Number(3.0)], &mut NoHost).unwrap_err();
            assert!(fault.exception.is_none());
            assert_eq!(r.value_bytes, bytes);
            assert!(r.transient_registration_is_empty());
        }
        r.begin_job();
        assert!(matches!(r.math_builtin(name, &[Value::Number(2.0), Value::Number(3.0)], &mut NoHost).unwrap(), Value::Number(_)));
        assert_eq!(r.value_bytes, bytes);
    }
}
#[test]
fn math_fixed_staging_abrupt_publication_roots_fresh_job_and_microtasks() {
    let mut r = Runtime::for_test();
    r.execute("var published,input={valueOf:function(){published={kept:7};while(true){}}};", &mut NoHost).unwrap();
    let limit = r.limits.steps;
    r.limits.steps = 2048;
    r.begin_job();
    let fault = r.execute("Math.pow(0,input);", &mut NoHost).unwrap_err();
    assert!(fault.contains("2048"), "{fault}");
    assert!(r.transient_registration_is_empty());
    r.limits.steps = limit;
    r.begin_job();
    r.execute("if(published.kept!==7)throw 'publication';var answer,tail=0;Promise.resolve().then(function(){answer=Math.imul({valueOf:function(){return -1;}},5);});Promise.resolve().then(function(){tail++;});", &mut NoHost).unwrap();
    assert!(r.microtask_checkpoint(&mut NoHost).unwrap().is_empty());
    r.begin_job();
    r.execute("if(answer!==-5||tail!==1)throw 'queue';", &mut NoHost).unwrap();
    assert!(r.transient_registration_is_empty());
}
