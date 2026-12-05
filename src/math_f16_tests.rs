//! Original binary16 narrowing witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{Err("No native reads".into())}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{Err("No native writes".into())}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{Err("No native calls".into())}
}
fn succeeds(s:&str){Runtime::for_test().execute(s,&mut NoHost).unwrap();}
// Independent mathematical decoding of finite nonnegative binary16 encodings.
fn half(bits:u16)->f64{let exponent=i32::from(bits>>10);let fraction=f64::from(bits&1023);if exponent==0{fraction*2.0f64.powi(-24)}else{(1024.0+fraction)*2.0f64.powi(exponent-25)}}
#[test]
fn math_f16round_all_finite_binary16_values_are_fixed_points(){for bits in 0..=0x7bff{let value=half(bits);for value in [value,-value]{assert_eq!(math_f16::round_to_f16(value).to_bits(),value.to_bits(),"{bits:#06x} {value}");}}}
#[test]
fn math_f16round_every_finite_gap_ties_even_and_adjacent_binary64_values(){for bits in 0..0x7bff{let lo=half(bits);let hi=half(bits+1);let mid=(lo+hi)*0.5;let even=if bits&1==0{lo}else{hi};for (value,expected) in [(f64::from_bits(mid.to_bits()-1),lo),(mid,even),(f64::from_bits(mid.to_bits()+1),hi)]{assert_eq!(math_f16::round_to_f16(value).to_bits(),expected.to_bits(),"gap{bits:#06x} value{value}");assert_eq!(math_f16::round_to_f16(-value).to_bits(),(-expected).to_bits(),"negative gap{bits:#06x}");}}}
#[test]
fn math_f16round_special_values_overflow_and_no_binary32_double_round(){
for value in [0.0,-0.0,f64::INFINITY,f64::NEG_INFINITY]{assert_eq!(math_f16::round_to_f16(value).to_bits(),value.to_bits());}assert!(math_f16::round_to_f16(f64::NAN).is_nan());for (value,expected) in [(65504.0,65504.0),(f64::from_bits(65520.0f64.to_bits()-1),65504.0),(65520.0,f64::INFINITY),(f64::MAX,f64::INFINITY),(f64::from_bits(1),0.0)]{for sign in [1.0,-1.0]{assert_eq!(math_f16::round_to_f16(value*sign).to_bits(),(expected*sign).to_bits());}}
let above=f64::from_bits(1.00048828125f64.to_bits()+1);assert_eq!(math_f16::round_to_f16(above),1.0009765625);assert_eq!(math_f16::round_to_f16(f64::from(above as f32)),1.0);
}
#[test]
fn math_f16round_metadata_conversion_once_reentrancy_and_unused_arguments(){succeeds(r#"
var f=Math.f16round,d=Object.getOwnPropertyDescriptor(Math,'f16round');if(f.name!=='f16round'||f.length!==1||!d.writable||d.enumerable||!d.configurable||Object.hasOwn(f,'prototype'))throw 'metadata';if(f(null)!==0||f(true)!==1||f('1.5')!==1.5||!Number.isNaN(f())||1/f(-0)!==-Infinity||f(Infinity)!==Infinity)throw 'primitive conversion';var calls=0,v={[Symbol.toPrimitive]:function(h){if(h!=='number')throw 'hint';calls++;Math.f16round=function(){return 'changed';};if(f(2)!==2)throw 'nested';return 1.0004882812500002;}};if(f(v,{valueOf:function(){throw 'unused';}})!==1.0009765625||calls!==1||Math.f16round(1)!=='changed')throw 'captured conversion';Math.f16round=f;for(var v of [Symbol(),BigInt(1)]){var caught;try{f(v);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'ToNumber TypeError';}var caught;try{new f(1);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'nonconstructor';
"#);}
#[test]
fn math_f16round_abrupt_identity_fallback_and_prior_author_effects(){succeeds(r#"
var f=Math.f16round,marker=new TypeError('author'),log='',caught;try{f({valueOf:function(){log+='v';throw marker;},toString:function(){log+='t';return '1';}});}catch(e){caught=e;}if(caught!==marker||log!=='v')throw 'abrupt identity';log='';if(f({valueOf:function(){log+='v';return {};},toString:function(){log+='t';return '1.5';}})!==1.5||log!=='vt')throw 'numeric fallback';
"#);}
#[test]
fn math_f16round_work_step_deadline_refusal_and_recovery(){for mode in 0..3{let mut r=Runtime::for_test();let before=r.value_bytes;r.begin_job();if mode==0{r.copy_bytes=0;}else if mode==1{r.steps=0;}else{r.steps=256;r.job_deadline=Instant::now();}let error=r.math_builtin("f16round",&[Value::String("1.25".into())],&mut NoHost).unwrap_err();assert!(error.exception.is_none()&&(error.message.contains("work")||error.message.contains("step")||error.message.contains("time")),"{}",error.message);assert_eq!(r.value_bytes,before);assert!(r.transient_registration_is_empty());r.begin_job();assert!(matches!(r.math_builtin("f16round",&[Value::Number(1.25)],&mut NoHost).unwrap(),Value::Number(n) if n==1.25));assert_eq!(r.value_bytes,before);}}
