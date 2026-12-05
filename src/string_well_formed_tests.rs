//! Original exact UTF-16 well-formedness and repair witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{Err("No native reads".into())}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{Err("No native writes".into())}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{Err("No native calls".into())}
}
fn succeeds(s:&str){Runtime::for_test().execute(s,&mut NoHost).unwrap();}

#[test]
fn string_well_formed_metadata_generic_primitives_and_rejected_receivers(){
 succeeds(r#"
for(var name of ['isWellFormed','toWellFormed']){var f=String.prototype[name],d=Object.getOwnPropertyDescriptor(String.prototype,name);if(typeof f!=='function'||f.length!==0||f.name!==name||!d.writable||d.enumerable||!d.configurable||Object.hasOwn(f,'prototype'))throw 'metadata';for(var value of [null,undefined,Symbol('no string')]){var caught;try{f.call(value);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'receiver TypeError';}var caught;try{new f();}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'nonconstructor';}
for(var value of [true,false,0,-0,NaN,Infinity,BigInt(17)])if(String.prototype.isWellFormed.call(value)!==true||String.prototype.toWellFormed.call(value)!==String(value))throw 'generic primitives';
"#);
}

#[test]
fn string_well_formed_exact_pairs_lone_surrogates_and_replacement_characters(){
 succeeds(r#"
var pairs=[['',''],['ASCII','ASCII'],['\u0000\ud7ff\ue000\ufffd','\u0000\ud7ff\ue000\ufffd'],['\ud800\udc00','\ud800\udc00'],['\udbff\udfff','\udbff\udfff'],['\ud800','\ufffd'],['\udfff','\ufffd'],['\udc00\ud800','\ufffd\ufffd'],['\ud800\ud800\udc00','\ufffd\ud800\udc00'],['\ud800\udc00\udfff','\ud800\udc00\ufffd'],['A\ud800B\udfffC','A\ufffdB\ufffdC'],['😀\ud800😀','😀\ufffd😀']];
for(var entry of pairs){var input=entry[0],expected=entry[1];if(input.isWellFormed()!==(input===expected)||input.toWellFormed()!==expected||!input.toWellFormed().isWellFormed()||input.toWellFormed().toWellFormed()!==expected||input.toWellFormed().length!==input.length)throw 'exact repair';if(new String(input).toWellFormed()!==expected||new String(input).isWellFormed()!==(input===expected))throw 'boxed exact string';}
if(String.fromCharCode(0xd800).isWellFormed()||String.fromCharCode(0xdc00).toWellFormed()!=='\ufffd'||String.fromCharCode(0xd800,0xdc00).toWellFormed()!=='𐀀')throw 'native producer';
"#);
}

#[test]
fn string_well_formed_all_single_code_units_and_pair_boundaries(){
 let mut r=Runtime::for_test();
 for unit in 0u16..=u16::MAX {r.begin_job();let actual=r.string_well_formed_value(Value::StringUnits(vec![unit]),false).unwrap();assert!(matches!(actual,Value::Bool(result) if result==!(0xd800..=0xdfff).contains(&unit)),"{unit:#06x}");}
 for (input,expected) in [(vec![0xd800,0xdc00],"𐀀"),(vec![0xdbff,0xdfff],"\u{10ffff}"),(vec![0xd800,0xd7ff,0xdc00],"�\u{d7ff}�"),(vec![0xdbff,0xe000,0xdfff],"�\u{e000}�")]{r.begin_job();assert!(matches!(r.string_well_formed_value(Value::StringUnits(input),true).unwrap(),Value::String(s) if s==expected));}
}

#[test]
fn string_well_formed_conversion_once_string_hint_unused_args_and_abrupt_identity(){
 succeeds(r#"
var check=String.prototype.isWellFormed,repair=String.prototype.toWellFormed,log='',receiver={[Symbol.toPrimitive]:function(hint){log+=hint;return '\ud800';}},extra={toString:function(){throw 'extra conversion';}};
if(check.call(receiver,extra)!==false||log!=='string')throw 'check conversion';log='';if(repair.call(receiver,extra)!=='\ufffd'||log!=='string')throw 'repair conversion';
var fallback={toString:function(){log+='t';return {};},valueOf:function(){log+='v';return '\udfff';}};log='';if(repair.call(fallback)!=='\ufffd'||log!=='tv')throw 'fallback order';
for(var f of [check,repair]){var marker=new TypeError('author'),caught;try{f.call({toString:function(){receiver.effect=7;throw marker;}});}catch(e){caught=e;}if(caught!==marker||receiver.effect!==7)throw 'abrupt identity';}
"#);
}

#[test]
fn string_well_formed_captured_methods_nested_conversion_and_exact_input(){
 succeeds(r#"
var check=String.prototype.isWellFormed,repair=String.prototype.toWellFormed,input='\ud800A\udfff',calls=0,receiver={toString:function(){calls++;String.prototype.toWellFormed=function(){return 'replacement';};if(repair.call('\udc00')!=='\ufffd'||check.call('😀')!==true)throw 'nested native';return input;}};
if(repair.call(receiver)!=='\ufffdA\ufffd'||calls!==1||input!=='\ud800A\udfff'||'x'.toWellFormed()!=='replacement')throw 'outer receiver';String.prototype.toWellFormed=repair;
var boxed=new String(input);boxed.toString=function(){calls++;return '\ud800\udc00';};if(check.call(boxed)!==true||repair.call(boxed)!=='𐀀'||calls!==3)throw 'generic boxed conversion';
"#);
}

#[test]
fn string_well_formed_work_steps_deadline_output_refusals_and_fresh_recovery(){
 for repair in [false,true]{for mode in 0..3{let mut r=Runtime::for_test();let before=r.value_bytes;r.begin_job();if mode==0{r.copy_bytes=0;}else if mode==1{r.steps=0;}else{r.steps=256;r.job_deadline=Instant::now();}let error=r.string_well_formed_value(Value::StringUnits(vec![0xd800]),repair).unwrap_err();assert!(error.exception.is_none()&&(error.message.contains("work")||error.message.contains("step")||error.message.contains("time")),"{}",error.message);assert_eq!(r.value_bytes,before);assert!(r.transient_registration_is_empty());r.begin_job();let result=r.string_well_formed_value(Value::StringUnits(vec![0xd800]),repair).unwrap();assert!(if repair{matches!(result,Value::String(s) if s=="�")}else{matches!(result,Value::Bool(false))});}}
 let mut r=Runtime::for_test();let cap=r.limits.capacity.string_bytes;let before=r.value_bytes;r.limits.capacity.string_bytes=2;r.begin_job();let error=r.string_well_formed_value(Value::StringUnits(vec![0xd800]),true).unwrap_err();assert!(error.exception.is_none()&&error.message.contains("String limit"));assert_eq!(r.value_bytes,before);r.limits.capacity.string_bytes=cap;r.begin_job();assert!(matches!(r.string_well_formed_value(Value::StringUnits(vec![0xd800]),true).unwrap(),Value::String(s) if s=="�"));assert!(r.transient_registration_is_empty());
}

#[test]
fn string_well_formed_repair_workspace_admission_and_interrupted_output_refund(){
 let mut r=Runtime::for_test();let before=r.value_bytes;let limit=r.limits.heap.retained_values;
 for headroom in 0..3{r.limits.heap.retained_values=before+headroom;r.begin_job();let error=r.string_well_formed_value(Value::StringUnits(vec![0xd800]),true).unwrap_err();assert!(error.exception.is_none()&&error.message.contains("workspace limit"),"{}",error.message);assert_eq!(r.value_bytes,before);}
 r.limits.heap.retained_values=before+3;r.begin_job();assert!(matches!(r.string_well_formed_value(Value::StringUnits(vec![0xd800]),true).unwrap(),Value::String(s) if s=="�"));assert_eq!(r.value_bytes,before);
 r.limits.heap.retained_values=limit;r.begin_job();r.steps=2;let error=r.string_well_formed_value(Value::StringUnits(vec![0xd800]),true).unwrap_err();assert!(error.exception.is_none()&&error.message.contains("step limit"));assert_eq!(r.value_bytes,before);assert!(r.transient_registration_is_empty());r.begin_job();assert!(matches!(r.string_well_formed_value(Value::StringUnits(vec![0xd800]),true).unwrap(),Value::String(s) if s=="�"));assert_eq!(r.value_bytes,before);
}
