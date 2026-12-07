//! Original exact-bit rounding and full-input radix Number witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("radix Number native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("radix Number native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("radix Number native call")}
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
fn radix_number_literal_single_round_guard_sticky_and_even_ties(){
 for (hex,bits) in [("20000000000001",0x4340000000000000),("20000000000003",0x4340000000000002),("3fffffffffffff",0x4350000000000000),("1000000000000080",0x43b0000000000000),("1000000000000081",0x43b0000000000001),("1000000000000180",0x43b0000000000002),("10000000000000801",0x43f0000000000001),("10000000000000800000000001",0x4630000000000001)] {
  assert_eq!(radix_number(hex,16).unwrap().to_bits(),bits,"{hex}");
  let source=format!("0x{hex}");let mut work=MAX_REGEXP_WORK;let tokens=tokenize(&source,&mut work).unwrap();assert!(matches!(tokens[0].kind,TokenKind::Number(v) if v.to_bits()==bits));
 }
}
#[test]
fn radix_number_literal_binary_octal_case_leading_zero_and_separators(){
 let n=(1u128<<60)+129;let expected=0x43b0000000000001;
 for (digits,radix,prefix) in [(format!("{n:b}"),2,"0B"),(format!("{n:o}"),8,"0O"),(format!("{n:X}"),16,"0X")] {
  assert_eq!(radix_number(&digits,radix).unwrap().to_bits(),expected);
  let separated=digits.chars().map(|c|c.to_string()).collect::<Vec<_>>().join("_");let source=format!("{prefix}000_{separated}");let mut work=MAX_REGEXP_WORK;let tokens=tokenize(&source,&mut work).unwrap();assert!(matches!(tokens[0].kind,TokenKind::Number(v) if v.to_bits()==expected));
 }
 for (digits,radix) in [("00000",2),("00000",8),("00000",16)]{assert_eq!(radix_number(digits,radix).unwrap().to_bits(),0);}
 check("if(0b0_0!==0||0o0_0!==0||0x00_FF!==255||0XfF!==255)throw 'small controls';");
}
#[test]
fn radix_number_literal_max_finite_overflow_midpoint_and_invalid_tail(){
 let max="1".repeat(53)+&"0".repeat(971);let below="1".repeat(53)+"0"+&"1".repeat(970);let tie="1".repeat(54)+&"0".repeat(970);let above="1".repeat(54)+&"0".repeat(969)+"1";
 for digits in [&max,&below]{assert_eq!(radix_number(digits,2).unwrap().to_bits(),f64::MAX.to_bits());}
 for digits in [&tie,&above,&("1".to_owned()+&"0".repeat(1024))]{assert_eq!(radix_number(digits,2),Some(f64::INFINITY));}
 for (text,radix) in [("f".repeat(1024)+"G",16),("1".repeat(2048)+"2",2),("7".repeat(1024)+"8",8)]{assert!(radix_number(&text,radix).is_none());}
 for text in ["","_1","1_0","-1","+1","1.0","1\u{0661}"]{assert!(radix_number(text,16).is_none());}
}
#[test]
fn radix_number_literal_runtime_function_keys_and_string_conversion(){
 let mut r=Runtime::for_capacity_test();r.execute(r#"function strict(){'use strict';return 0x1000000000000081;}function sloppy(){return 0x1000_0000_0000_0081;}var expected=1152921504606847232;if(strict()!==expected||sloppy()!==expected||strict.toString().indexOf('0x1000000000000081')<0||Function('return 0x1000000000000081;')()!==expected)throw 'rounded runtime';var o={0x1000000000000081:'exact'};var {0x1000000000000081:v}=o;if(o[expected]!=='exact'||v!=='exact'||Object.hasOwn(o,'1152921504606847000'))throw 'canonical keys';class C{0x1000000000000081(){return 'method';}}if(new C()[expected]()!=='method')throw 'class key';if(Number('0x1000000000000081')!==expected||Number('0X1000000000000081')!==expected||!Number.isNaN(Number('0x1_0'))||!Number.isNaN(Number('-0x10'))||parseFloat('0x10')!==0)throw 'string grammar';if(0x1000000000000081n.toString()!=='1152921504606847105')throw 'exact BigInt distinct';"#,&mut EvalHost).unwrap();clean(&r);
}
#[test]
fn radix_number_literal_invalid_tail_is_syntax_before_effects_even_after_overflow(){
 let invalid=format!("0x{}G","f".repeat(1024));let mut work=MAX_REGEXP_WORK;let e=tokenize(&invalid,&mut work).err().unwrap();assert!(matches!(e.exception.as_deref(),Some(Exception::Error("SyntaxError"))));
 let mut r=Runtime::for_capacity_test();r.execute("var marker=0;",&mut NoHost).unwrap();assert!(r.execute(&format!("marker=1;var bad={invalid};"),&mut NoHost).is_err());clean(&r);r.execute("if(marker!==0||0x1000000000000081!==1152921504606847232)throw 'fresh recovery';",&mut NoHost).unwrap();clean(&r);
}
#[test]
fn radix_number_literal_conversion_checkpoint_deadline_and_fresh_recovery(){
 // The invalid final byte prevents a final-only checkpoint from satisfying
 // the second poll: periodic conversion polling must run before that byte.
 let digits="0".repeat(65_536)+"g";let interrupt=ExecutionInterrupt::new();let mut polls=0;
 let e=radix_number_literal::parse_checked(&digits,16,||{polls+=1;if polls==2{interrupt.cancel();}check_interrupt(Some(&interrupt))}).err().unwrap();assert_eq!(polls,2);assert!(e.message.contains("cancelled")&&e.exception.is_none());
 let mut polls=0;let e=radix_number_literal::parse_checked(&digits,16,||{polls+=1;check_compilation_deadline(if polls==2{Some(Instant::now()-Duration::from_secs(1))}else{None})}).err().unwrap();assert_eq!(polls,2);assert!(e.message.contains("deadline")&&e.exception.is_none());
 assert_eq!(radix_number_literal::parse_checked("1000000000000081",16,||Ok(())).unwrap().unwrap().to_bits(),0x43b0000000000001);
 check("if(0x1000000000000081!==1152921504606847232)throw 'fresh conversion';");
}
