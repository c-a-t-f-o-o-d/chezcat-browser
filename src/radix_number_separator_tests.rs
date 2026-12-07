//! Original selected binary/octal/hex Number separator witnesses.
use super::*;
struct NoHost;
impl Host for NoHost{
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("radix lexer native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("radix lexer native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("radix lexer native call")}
}
struct EvalHost;
impl Host for EvalHost{
 fn get(&mut self,o:u32,k:&str)->Result<Value,String>{NoHost.get(o,k)}
 fn set(&mut self,o:u32,k:&str,v:Value)->Result<(),String>{NoHost.set(o,k,v)}
 fn call(&mut self,o:u32,k:&str,v:&[Value])->Result<Value,String>{NoHost.call(o,k,v)}
 fn allow_eval(&mut self)->Result<bool,String>{Ok(true)}
}
fn clean(r:&Runtime){assert!(r.transient_registration_is_empty());assert_eq!(r.call_depth,0);assert_eq!(r.eval_depth,0);}
fn check(s:&str){let mut r=Runtime::for_capacity_test();r.execute(s,&mut NoHost).unwrap();clean(&r);}
#[test]
fn radix_number_separator_values_prefix_case_and_unchanged_numeric_routes(){
 check(r#"if(0xA_B!==171||0Xa_b!==171||0o7_7!==63||0O7_7!==63||0b1_0_1!==5||0B1_0_1!==5||0x00_FF!==255||0b0_0!==0||0o0_0!==0)throw 'radix separators';if(0xA_BC_DE_F0!==0xABCDEF0||0xA_BC_DE_F0_12_34_56_78!==0xABCDEF012345678)throw 'existing numeric conversion';if(1_234.5_6!==1234.56||1_234n!==1234n||0x10!==16||0o10!==8||0b10!==2)throw 'numeric controls';"#);
}
#[test]
fn radix_number_separator_canonical_object_class_binding_and_members(){
 check(r#"var o={0xA_B:'hex',0o7_7:'octal',0b1_0_1:'binary'};var {0xA_B:h,0o7_7:o1,0b1_0_1:b}=o;if(h!=='hex'||o1!=='octal'||b!=='binary'||Object.hasOwn(o,'0xA_B'))throw 'canonical keys';class C{0xA_B(){return 171;}static 0o7_7(){return 63;}}if(new C()['171']()!==171||C['63']()!==63||0xA_B.toString()!=='171'||0o7_7.toString()!=='63'||0b1_0_1.toString()!=='5')throw 'class/member';"#);
}
#[test]
fn radix_number_separator_source_strict_sloppy_functions_and_string_grammar(){
 let mut r=Runtime::for_capacity_test();r.execute(r#"function strict(){'use strict';return 0xA_B;}function sloppy(){return 0b1_0_1;}if(strict()!==171||sloppy()!==5||strict.toString().indexOf('0xA_B')<0||Function('return 0o7_7;')()!==63)throw 'source/functions';if(!Number.isNaN(Number('0xA_B'))||Number('0xAB')!==171||parseInt('0xA_B',16)!==10)throw 'string grammar';"#,&mut EvalHost).unwrap();clean(&r);
}
#[test]
fn radix_number_separator_invalid_forms_are_syntax_errors_before_prefix_effects(){
 let invalid=["0x_A0","0b_1","0o_7","0xA_","0b1_","0o7_","0xA__B","0b1__0","0o7__0","0b1_2","0o7_8","0b12_0","0o78_0","0b2_0","0o8_0","0xAg_B","0b1z_0","0xA_G","0xA_Bz",r"0xA_B\u0061","0xA_Bnn","0b1_0n2",r"0o7_7n\u0061","0xA_Bn\u{200c}"];
 let mut r=Runtime::for_capacity_test();r.execute("var marker=0;",&mut NoHost).unwrap();
 for source in invalid {
  let input=format!("marker=1;var value={source};");assert!(r.execute(&input,&mut NoHost).is_err(),"{source}");clean(&r);r.execute("if(marker!==0)throw 'prefix executed';",&mut NoHost).unwrap();
  let input=format!("var caught=undefined;try{{Function({:?});}}catch(e){{caught=e;}}if(!(caught instanceof SyntaxError))throw 'radix separator SyntaxError';",format!("return {source};"));r.execute(&input,&mut EvalHost).unwrap();clean(&r);
 }
 r.execute("if(0xA_B!==171)throw 'fresh recovery';",&mut NoHost).unwrap();clean(&r);
}
#[test]
fn radix_number_separator_actual_normalization_workspace_and_recovery(){
 let source="0x".to_owned()+&"A_".repeat(127)+"A";let length=128;
 let mut cap=limits::REGRESSION_CAPACITIES;cap.compilation_bytes=source.len()*2+size_of::<Token>()+length-1;
 let mut work=MAX_REGEXP_WORK;let error=tokenize_with_capacity(&source,&mut work,cap).err().unwrap();assert!(error.exception.is_none()&&error.message.contains("compilation storage"));
 cap.compilation_bytes+=1;let mut work=MAX_REGEXP_WORK;let tokens=tokenize_with_capacity(&source,&mut work,cap).unwrap();let expected=radix_number(&"A".repeat(128),16).unwrap();assert!(matches!(tokens[0].kind,TokenKind::Number(v) if v==expected));assert!(matches!(tokens[1].kind,TokenKind::End));
 check("if(0xA_B!==171)throw 'fresh workspace';");
}
#[test]
fn radix_number_separator_bigint_scope_never_publishes_a_rounded_number(){
 let mut r=Runtime::for_capacity_test();r.execute("var marker=0;",&mut NoHost).unwrap();
 for source in ["0xA_Bn","0o7_7n","0b1_0n"]{
  let mut work=MAX_REGEXP_WORK;let error=tokenize(source,&mut work).err().unwrap();assert!(error.exception.is_none()&&error.message.contains("Radix BigInt literals are not implemented"));
  assert!(r.execute(&format!("marker=1;var value={source};"),&mut NoHost).is_err());clean(&r);r.execute("if(marker!==0)throw 'unsupported BigInt prefix';",&mut NoHost).unwrap();
 }
 r.execute("if(0xA_B!==171||1_000n!==1000n)throw 'fresh numeric recovery';",&mut NoHost).unwrap();clean(&r);
}

#[test]
fn radix_number_separator_invalid_unseparated_digit_controls_remain_separate(){
 for source in ["0b12","0o78"]{
  let mut work=MAX_REGEXP_WORK;let error=tokenize(source,&mut work).err().unwrap();assert!(error.exception.is_none()&&error.message.contains("Invalid or unsupported numeric literal"));
 }
}
