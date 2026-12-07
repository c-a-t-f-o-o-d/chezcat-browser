//! Original exact radix BigInt and compiler resource/interrupt witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("radix BigInt native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("radix BigInt native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("radix BigInt native call")}
}
struct EvalHost;
impl Host for EvalHost {
 fn get(&mut self,o:u32,k:&str)->Result<Value,String>{NoHost.get(o,k)}
 fn set(&mut self,o:u32,k:&str,v:Value)->Result<(),String>{NoHost.set(o,k,v)}
 fn call(&mut self,o:u32,k:&str,v:&[Value])->Result<Value,String>{NoHost.call(o,k,v)}
 fn allow_eval(&mut self)->Result<bool,String>{Ok(true)}
}
fn clean(r:&Runtime){assert!(r.transient_registration_is_empty());assert_eq!(r.call_depth,0);assert_eq!(r.eval_depth,0);}
fn check(s:&str){let mut r=Runtime::for_capacity_test();r.execute(s,&mut NoHost).unwrap();clean(&r);}
#[test]
fn radix_bigint_literal_exact_large_values_zero_case_and_separators(){
 check(r#"if(0xffff_ffff_ffff_ffffn.toString()!=='18446744073709551615'||0x1_0000_0000_0000_0000n.toString()!=='18446744073709551616'||0o2_000_000_000_000_000_000_000n.toString()!=='18446744073709551616')throw 'exact large';if(0XFFFFFFFFFFFFFFFFn!==BigInt('18446744073709551615')||0x20000000000001n!==9007199254740993n||0b10n!==2n||0B1_0_1n!==5n||0O7_7n!==63n)throw 'case/radix';if(0x0000n!==0n||0o0_0n!==0n||0b0_0_0n!==0n||0x00_0Fn!==15n||0x01n!==1n||typeof 0x1n!=='bigint'||0x1n===1)throw 'zero/type';"#);
 // The sign is a separate operator; BigInt unary arithmetic is a
 // distinct evaluator requirement and is not introduced by literal lexing.
 let mut work=MAX_REGEXP_WORK;let tokens=tokenize("-0xFn",&mut work).unwrap();
 assert!(matches!(tokens[0].kind,TokenKind::Punct("-"))&&matches!(&tokens[1].kind,TokenKind::BigInt(v) if v.as_ref()=="15"));
 let literal=format!("0b1{}n","0".repeat(64));check(&format!("if({literal}.toString()!=='18446744073709551616')throw 'binary beyond u64';"));
}
#[test]
fn radix_bigint_literal_canonical_object_class_and_binding_keys(){
 check(r#"var o={0x20000000000001n:'exact',get 0b1_0n(){return 'getter';},0o7_7n(){return 'method';}};var {0x20_0000_0000_0001n:v}=o;if(v!=='exact'||o['9007199254740993']!=='exact'||Object.hasOwn(o,'9007199254740992')||o[2]!=='getter'||o[63]()!=='method')throw 'object/binding keys';class C{0x20000000000001n(){return 'exact';}get 0b1_0n(){return 'getter';}static 0o7_7n(){return 'static';}}if(new C()['9007199254740993']()!=='exact'||new C()[2]!=='getter'||C[63]()!=='static')throw 'class keys';"#);
}
#[test]
fn radix_bigint_literal_functions_source_templates_and_realms(){
 let mut r=Runtime::for_capacity_test();r.execute(r#"function strict(){'use strict';return 0xA_Bn;}function sloppy(){return 0o2_5_3n;}if(strict()!==171n||sloppy()!==171n||strict.toString().indexOf('0xA_Bn')<0||Function('return 0b1010_1011n;')()!==171n)throw 'function/source';if(`${0x20000000000001n}`!=='9007199254740993')throw 'template';if(false){0x10n / 2n;}var v=0xFn;if(!/x/.test('x')||v!==15n)throw 'lexical goal';function asi(){return
 0xFn;}if(asi()!==undefined)throw 'ASI';BigInt.prototype.radixWitness=7;"#,&mut EvalHost).unwrap();clean(&r);
 check("if(0xFn.radixWitness!==undefined||0xFn.toString()!=='15')throw 'realm isolation';");
}
#[test]
fn radix_bigint_literal_invalid_syntax_precedes_prefix_effects(){
 let mut r=Runtime::for_capacity_test();r.execute("var marker=0;",&mut NoHost).unwrap();
 for source in ["0xn","0bn","0on","0x_n","0b1_n","0o7__7n","0b12n","0o78n","0xGFn","0x1nn","0b1n2",r"0x1n\u0061","0o7n\u{200c}"] {
  let mut work=MAX_REGEXP_WORK;let e=tokenize(source,&mut work).err().unwrap();assert!(matches!(e.exception.as_deref(),Some(Exception::Error("SyntaxError"))),"{source}: {}",e.message);
  assert!(r.execute(&format!("marker=1;var bad={source};"),&mut NoHost).is_err());clean(&r);
  let input=format!("var caught=undefined;try{{Function({:?});}}catch(e){{caught=e;}}if(!(caught instanceof SyntaxError)||marker!==0)throw 'typed invalid radix';",format!("return {source};"));r.execute(&input,&mut EvalHost).unwrap();clean(&r);
 }
 r.execute("if(0xABn!==171n)throw 'fresh recovery';",&mut NoHost).unwrap();clean(&r);
}
#[test]
fn radix_bigint_literal_actual_conversion_peak_and_string_capacity(){
 let mut cap=limits::REGRESSION_CAPACITIES;
 // Actual word, decimal staging and Arc data/header simultaneous peak.
 let peak=size_of::<u32>()+2+2+2*size_of::<usize>();let zero_peak=1+1+2*size_of::<usize>();
 assert_eq!(&*radix_bigint_literal::convert(b"f",16,peak,cap,||Ok(())).unwrap(),"15");
 let e=radix_bigint_literal::convert(b"f",16,peak-1,cap,||Ok(())).err().unwrap();assert!(e.exception.is_none()&&e.message.contains("compilation storage"));
 assert_eq!(&*radix_bigint_literal::convert(b"000",16,zero_peak,cap,||Ok(())).unwrap(),"0");
 cap.string_bytes=1;let e=radix_bigint_literal::convert(b"f",16,100,cap,||Ok(())).err().unwrap();assert!(e.message.contains("BigInt literal payload"));
 cap.string_bytes=2;assert_eq!(&*radix_bigint_literal::convert(b"f",16,peak,cap,||Ok(())).unwrap(),"15");
 // Reallocation must admit the old and next word allocations together.
 let e=radix_bigint_literal::convert(b"ffffffff",16,3*size_of::<u32>()-1,limits::REGRESSION_CAPACITIES,||Ok(())).err().unwrap();assert!(e.message.contains("compilation storage"));
 // This payload is already impossible at the first chunk. No word
 // allocation or later inner-work checkpoint may supersede that guard.
 cap.string_bytes=1;let digits=vec![b'f';2048];let mut polls=0;
 let e=radix_bigint_literal::convert(&digits,16,0,cap,||{polls+=1;if polls>1{Err(Fault::new("late checkpoint must not run"))}else{Ok(())}}).err().unwrap();
 assert_eq!(polls,1);assert!(e.message.contains("BigInt literal payload"));
 check("if(0xffffn!==65535n)throw 'fresh workspace';");
}
#[test]
fn radix_bigint_literal_token_workspace_payload_and_key_limits(){
 let source="0x20000000000001n";let mut cap=limits::REGRESSION_CAPACITIES;cap.string_bytes=15;let mut work=MAX_REGEXP_WORK;
 assert!(tokenize_with_capacity(source,&mut work,cap).err().unwrap().message.contains("BigInt literal payload"));
 cap=limits::REGRESSION_CAPACITIES;cap.compilation_bytes=source.len()*2+size_of::<Token>()+1;let mut work=MAX_REGEXP_WORK;assert!(tokenize_with_capacity(source,&mut work,cap).err().unwrap().message.contains("compilation storage"));
 for s in ["var o={0xFn:1};","var {0xFn:v}={};","class C{0xFn(){}}"] {
  let mut c=limits::REGRESSION_CAPACITIES;c.property_bytes=1;let mut work=MAX_REGEXP_WORK;assert!(Parser::parse_context_with_capacity(s,&mut work,false,0,c,limits::REGRESSION_HEAP).err().unwrap().message.contains("Property-name limit"));
  c.property_bytes=2;let mut work=MAX_REGEXP_WORK;Parser::parse_context_with_capacity(s,&mut work,false,0,c,limits::REGRESSION_HEAP).unwrap();
 }
 check("if(({0xFn:1})['15']!==1)throw 'fresh key';");
}
#[test]
fn radix_bigint_literal_inner_work_interrupt_deadline_and_fresh_generation(){
 // With only 2048 input bytes and fewer than 300 output words, a third
 // callback cannot occur without polling the inner multiplication work.
 let digits=vec![b'f';2048];let cap=limits::REGRESSION_CAPACITIES;let interrupt=ExecutionInterrupt::new();let mut polls=0;
 let e=radix_bigint_literal::convert(&digits,16,cap.compilation_bytes,cap,||{polls+=1;if polls==3{interrupt.cancel();}check_interrupt(Some(&interrupt))}).err().unwrap();assert_eq!(polls,3);assert!(e.message.contains("cancelled")&&e.exception.is_none());
 let mut polls=0;let e=radix_bigint_literal::convert(&digits,16,cap.compilation_bytes,cap,||{polls+=1;check_compilation_deadline(if polls==3{Some(Instant::now()-Duration::from_secs(1))}else{None})}).err().unwrap();assert_eq!(polls,3);assert!(e.exception.is_none());
 let mut work=MAX_REGEXP_WORK;assert!(tokenize_interruptible("0xFFn",&mut work,cap,None,Some(&interrupt)).err().unwrap().message.contains("cancelled"));
 let fresh=ExecutionInterrupt::new();let mut work=MAX_REGEXP_WORK;let (tokens,_)=tokenize_interruptible("0xFFn",&mut work,cap,None,Some(&fresh)).unwrap();assert!(matches!(&tokens[0].kind,TokenKind::BigInt(v) if v.as_ref()=="255"));
 check("if(0xFFn!==255n)throw 'fresh generation';");
}
