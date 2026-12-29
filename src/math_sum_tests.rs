//! Original exact-sum arithmetic and observable iterator witnesses.
use super::*;
use std::time::Instant;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { Err("No native reads".into()) }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { Err("No native writes".into()) }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { Err("No native calls".into()) }
}
fn succeeds(s: &str) { Runtime::for_test().execute(s, &mut NoHost).unwrap(); }
fn sum(values: &[f64]) -> f64 { let mut s = ExactSum::new(); for v in values { s.add(*v); } s.finish() }
fn same(values: &[f64], expected: f64) { assert_eq!(sum(values).to_bits(), expected.to_bits(), "{values:?}"); }

#[test]
fn math_sum_precise_integer_oracle_and_cancellation_across_every_exponent() {
    // Integer arithmetic independently supplies the exact expected sums; all
    // these quarter-integers are exactly representable before and after adding.
    for a in -33..=33 { for b in -7..=7 { for c in [-11, 0, 13] {
        let expected = f64::from(a + b + c) / 4.0;
        same(&[f64::from(a)/4.0, f64::from(b)/4.0, f64::from(c)/4.0], expected);
    } } }
    for exponent in 0..=2046u64 {
        let n = f64::from_bits((exponent << 52) | 0x0005_4321_8765_abcd);
        for n in [n, -n] {
            for values in [[f64::MAX,n,-f64::MAX], [n,f64::MAX,-f64::MAX], [f64::MAX,-f64::MAX,n]] { same(&values, n); }
        }
    }
    same(&[f64::MAX,f64::MAX,-f64::MAX],f64::MAX);
    same(&[-f64::MAX,-f64::MAX,f64::MAX],-f64::MAX);
    same(&[1e16,1.0,-1e16],1.0);
}

#[test]
fn math_sum_precise_every_normal_rounding_binade_ties_sticky_and_overflow() {
    let tiny = f64::from_bits(1);
    for exponent in 2..=2046u64 {
        let bits = exponent << 52;
        let base = f64::from_bits(bits);
        let next = f64::from_bits(bits+1);
        let half = (next-base)*0.5;
        for sign in [1.0,-1.0] {
            same(&[sign*base,sign*half],sign*base);
            same(&[sign*base,sign*half,sign*tiny],sign*next);
            same(&[sign*next,sign*half],sign*f64::from_bits(bits+2));
        }
    }
    same(&[tiny,tiny,-tiny],tiny);
    same(&[f64::from_bits((1u64<<52)-1),tiny],f64::MIN_POSITIVE);
    let overflow_half = f64::from_bits((1993u64)<<52); // 2^970
    same(&[f64::MAX,overflow_half],f64::INFINITY);
    same(&[f64::MAX,overflow_half,-tiny],f64::MAX);
    same(&[-f64::MAX,-overflow_half,tiny],-f64::MAX);
    same(&[f64::MAX,overflow_half*0.5],f64::MAX);
}

#[test]
fn math_sum_precise_metadata_zero_sign_and_numbers_only_without_coercion() { succeeds(r#"
var f=Math.sumPrecise,d=Object.getOwnPropertyDescriptor(Math,'sumPrecise');if(f.name!=='sumPrecise'||f.length!==1||!d.writable||d.enumerable||!d.configurable||Object.hasOwn(f,'prototype'))throw 'metadata';
if(1/f([])!==-Infinity||1/f([-0,-0])!==-Infinity||1/f([-0,0])!==Infinity||1/f([1,-1])!==Infinity)throw 'zero signs';
if(f.call(null,new Set([1e16,1,-1e16]))!==1||f(new Float64Array([2,3]))!==5||f([2,3],{valueOf:function(){throw 'unused';}})!==5)throw 'iterables';
var calls=0,poison={valueOf:function(){calls++;throw 'coercion';},toString:function(){calls++;throw 'coercion';}};
for(var items of [[poison],['1'],[true],[null],[undefined],[Symbol()],[BigInt(1)],[new Number(1)],Array(1),'1',null,undefined,3,{}]){var caught;try{f(items);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'Number-only';}if(calls)throw 'coerced element';var caught;try{new f([]);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'constructor';
"#); }

#[test]
fn math_sum_precise_nonfinite_states_still_consume_and_validate() { succeeds(r#"
var f=Math.sumPrecise;for(var items of [[NaN],[Infinity,-Infinity],[-Infinity,Infinity],[Infinity,NaN]])if(!Number.isNaN(f(items)))throw 'NaN';if(f([Infinity,1,-0,Infinity])!==Infinity||f([-Infinity,1,-0,-Infinity])!==-Infinity)throw 'infinity';
for(var first of [NaN,Infinity,-Infinity]){var n=0,closed=0,it={next:function(){n++;return n===1?{value:first,done:false}:n===2?{value:'bad',done:false}:{done:true};},return:function(){closed++;return {};}};var source={[Symbol.iterator]:function(){return it;}};var caught;try{f(source);}catch(e){caught=e;}if(!(caught instanceof TypeError)||n!==2||closed!==1)throw 'continued validation';}
var marker=new TypeError('next'),n=0,it={next:function(){if(n++)throw marker;return {value:NaN,done:false};},return:function(){throw 'must not close';}},caught;try{f({[Symbol.iterator]:function(){return it;}});}catch(e){caught=e;}if(caught!==marker||n!==2)throw 'continued iteration';
"#); }

#[test]
fn math_sum_precise_iterator_order_cached_next_and_reentrant_native() { succeeds(r#"
var f=Math.sumPrecise,log='',index=0,it={get next(){log+='n';return function(){log+='s';Object.defineProperty(it,'next',{value:function(){throw 'changed next';},configurable:true});if(index++===2)return {get done(){log+='d';return true;},get value(){throw 'unused done value';}};return {get done(){log+='d';return false;},get value(){log+='v';if(f([1e16,2,-1e16])!==2)throw 'nested';return index;}};};},return:function(){throw 'normal completion must not close';}},source={get [Symbol.iterator](){log+='g';return function(){log+='i';Math.sumPrecise=function(){throw 'replacement';};return it;};}};
if(f(source)!==3||log!=='ginsdvsdvsd')throw 'order/cache/reentrancy';Math.sumPrecise=f;
"#); }

#[test]
fn math_sum_precise_abrupt_identity_and_iterator_close_precedence() { succeeds(r#"
var f=Math.sumPrecise,marker=new TypeError('author');
for(var stage of ['method','nextGetter','next','done','value']){var closed=0,it={get next(){if(stage==='nextGetter')throw marker;return function(){if(stage==='next')throw marker;return {get done(){if(stage==='done')throw marker;return false;},get value(){if(stage==='value')throw marker;return 'bad';}};}},return:function(){closed++;return {};}};var source={get [Symbol.iterator](){if(stage==='method')throw marker;return function(){return it;};}},caught;try{f(source);}catch(e){caught=e;}if(caught!==marker||closed)throw 'abrupt identity/no close';}
for(var mode of [0,1,2]){var calls=0,it={next:function(){return {value:'bad',done:false};},get return(){calls++;if(mode===0)throw marker;return function(){calls++;if(mode===1)throw marker;return 3;};}},caught;try{f({[Symbol.iterator]:function(){return it;}});}catch(e){caught=e;}if(!(caught instanceof TypeError)||caught===marker||calls!==(mode===0?1:2))throw 'validation throw wins';}
"#); }

#[test]
fn math_sum_precise_workspace_work_step_deadline_refusal_and_recovery() {
    for mode in 0..4 {
        let mut r=Runtime::for_test();
        r.execute("var sumIt={next:function(){return {done:true};}};var sumSource={[Symbol.iterator]:function(){return sumIt;}};",&mut NoHost).unwrap();
        let source=r.binding_value(r.global_environment,"sumSource").unwrap();
        // Acquisition can legitimately retain callback environments. Measure
        // scratch ownership after those mandatory observable operations.
        let method=r.iterator_method(&source,&mut NoHost).unwrap().unwrap();
        let item=r.copy_value(&source).unwrap();
        let iterator=r.iterator_from_method(item,method,&mut NoHost).unwrap();
        let before=r.value_bytes;
        let retained=r.limits.heap.retained_values;
        r.begin_job();
        if mode==0 { r.limits.heap.retained_values=before+std::mem::size_of::<ExactSum>()-1; }
        else if mode==1 { r.copy_bytes=0; }
        else if mode==2 { r.steps=0; }
        else { r.steps=256; r.job_deadline=Instant::now(); }
        let error=r.math_sum_iterator(iterator,&mut NoHost).unwrap_err();
        assert!(error.exception.is_none(),"{}",error.message);
        assert_eq!(r.value_bytes,before,"mode{mode}: {}",error.message);
        assert!(r.transient_registration_is_empty());
        r.limits.heap.retained_values=retained;
        r.begin_job();
        assert!(matches!(r.math_sum_precise(&source,&mut NoHost).unwrap(),Value::Number(n) if n.to_bits()==(-0.0f64).to_bits()));
    }
}

#[test]
fn math_sum_precise_prior_author_mutations_survive_later_invalid_element() { succeeds(r#"
var log='',published,closed=0,index=0,it={next:function(){index++;if(index===1){published={kept:'yes'};log+='one';return {value:2,done:false};}log+='bad';return {value:{valueOf:function(){throw 'never';}},done:false};},return:function(){closed++;log+='close';return {};}};var caught;try{Math.sumPrecise({[Symbol.iterator]:function(){return it;}});}catch(e){caught=e;}if(!(caught instanceof TypeError)||published.kept!=='yes'||closed!==1||log!=='onebadclose')throw 'prior effects';if(Math.sumPrecise([1e16,3,-1e16])!==3)throw 'fresh recovery';
"#); }

#[test]
fn math_rounding_preserves_infinities_integral_boundaries_and_abrupt_conversions() {
    succeeds(r#"
var marker={},calls=0,bad={valueOf:function(){calls++;throw marker;}};
for(var f of [Math.floor,Math.ceil,Math.round,Math.trunc,Math.sign]){
    var expected=f===Math.sign?1:Infinity;
    if(f(Infinity)!==expected||f(-Infinity)!==-expected)throw 'infinity';
    try{f(BigInt(1));throw 'accepted';}catch(e){if(!(e instanceof TypeError))throw e;}
    try{f(bad);throw 'converted';}catch(e){if(e!==marker)throw e;}
}
if(calls!==5)throw 'count';
for(var n of [4503599627370496,4503599627370497,9007199254740991,9007199254740992,9007199254740994]){
    if(Math.round(n)!==n||Math.round(-n)!==-n||Math.trunc(n)!==n||Math.floor(n)!==n||Math.ceil(n)!==n)throw 'integer';
}
if(Math.round(4503599627370495.5)!==4503599627370496||Math.round(-4503599627370495.5)!==-4503599627370495)throw 'half';
if(!Object.is(Math.floor(-0),-0)||!Object.is(Math.trunc(-0),-0)||!Object.is(Math.abs(-0),0))throw 'zero';
"#);
}
