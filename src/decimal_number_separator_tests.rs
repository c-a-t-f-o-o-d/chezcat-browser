//! Original decimal Number separator grammar and ownership witnesses.
use super::*;
struct NoHost;
impl Host for NoHost{
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("numeric lexer native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("numeric lexer native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("numeric lexer native call")}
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
fn decimal_number_separator_integer_fraction_exponent_rounding_and_scalar_controls(){
 check(r#"if(1_000!==1000||1_2_3!==123||.1_2!==0.12||1_2.!==12||1_2.3_4!==12.34||1_2e2!==1200||1e1_0!==10000000000||1_2.3_4e+1!==123.4||1_2e-1!==1.2)throw 'decimal grammar';if(9_007_199_254_740_993!==9007199254740992||1e3_0_9!==Infinity||1e-9_9_9!==0||!Object.is(-0.0_0,-0))throw 'rounding';if(0!==0||0.12!==.12||1e2!==100||0x10!==16||0o10!==8||0b10!==2||1_000n!==1000n)throw 'unchanged routes';"#);
}
#[test]
fn decimal_number_separator_source_strict_sloppy_and_string_grammar_unchanged(){
 let mut r=Runtime::for_capacity_test();r.execute(r#"function strict(){'use strict';return 1_234.5_6;}function sloppy(){return 1_234.5_6;}if(strict()!==1234.56||sloppy()!==1234.56||strict.toString().indexOf('1_234.5_6')<0||Function('return 1_2e+2;')()!==1200)throw 'source/function';if(!Number.isNaN(Number('1_000'))||parseFloat('1_000')!==1||parseInt('1_000')!==1)throw 'string grammar';"#,&mut EvalHost).unwrap();clean(&r);
 assert_eq!(crate::decimal_number::html_float("1_000"),Some(1.0));
 assert_eq!(crate::decimal_number::html_float("1.2_3"),Some(1.2));
}
#[test]
fn decimal_number_separator_canonical_object_class_and_destructuring_keys(){
 check(r#"var o={1_2:'integer',1_2.3_4:'fraction',9_007_199_254_740_993:'rounded'};var {1_2:a,1_2.3_4:b}=o;if(a!=='integer'||b!=='fraction'||o['9007199254740992']!=='rounded'||Object.hasOwn(o,'1_2'))throw 'object/binding';class C{1_2(){return 12;}static 1_2.3_4(){return 34;}}if(new C()['12']()!==12||C['12.34']()!==34)throw 'class';"#);
}
#[test]
fn decimal_number_separator_invalid_forms_catchable_syntax_and_no_prefix_execution(){
 let invalid=["1__0","1_","0_1","00.1_2","01_2","1_.2","1._2",".1_","._1","1_e2","1e_2","1e+_2","1e2_","1_2e","1_2e+","1_2name",r"1_2\u0061"];
 let mut r=Runtime::for_capacity_test();r.execute("var marker=0;",&mut NoHost).unwrap();
 for source in invalid {
  let input=format!("marker=1;var value={source};");assert!(r.execute(&input,&mut NoHost).is_err(),"{source}");clean(&r);r.execute("if(marker!==0)throw 'prefix executed';",&mut NoHost).unwrap();
  let input=format!("var caught=undefined;try{{Function({:?});}}catch(e){{caught=e;}}if(!(caught instanceof SyntaxError))throw 'separator SyntaxError';",format!("return {source};"));r.execute(&input,&mut EvalHost).unwrap();clean(&r);
 }
 r.execute("if(1_234!==1234)throw 'fresh recovery';",&mut NoHost).unwrap();clean(&r);
}
#[test]
fn decimal_number_separator_actual_normalization_workspace_and_recovery(){
 let source="1_".repeat(127)+"1";let length=128;
 let mut cap=limits::REGRESSION_CAPACITIES;cap.compilation_bytes=source.len()*2+size_of::<Token>()+length-1;
 let mut work=MAX_REGEXP_WORK;let e=tokenize_with_capacity(&source,&mut work,cap).err().unwrap();assert!(e.exception.is_none()&&e.message.contains("compilation storage"));
 cap.compilation_bytes+=1;let mut work=MAX_REGEXP_WORK;let tokens=tokenize_with_capacity(&source,&mut work,cap).unwrap();let expected="1".repeat(128).parse::<f64>().unwrap();assert!(matches!(tokens[0].kind,TokenKind::Number(v) if v==expected));assert!(matches!(tokens[1].kind,TokenKind::End));
 check("if(1_234!==1234)throw 'fresh workspace';");
}

#[test]
fn decimal_number_separator_member_access_stops_at_authoritative_literal_boundary(){
 check(r#"if(1_2..toString()!=='12'||1.2_3.toString()!=='1.23'||1e1_0.toString()!=='10000000000'||.1_2.toString()!=='0.12')throw 'separated Number member';"#);
 // Ordinary members now share the same authoritative Number/dot boundary.
 for source in ["1.._name","1e2._name"] {
  let mut work=MAX_REGEXP_WORK;let tokens=tokenize(source,&mut work).unwrap();
  assert!(matches!(tokens[0].kind,TokenKind::Number(_))&&matches!(tokens[1].kind,TokenKind::Punct(".")));
  assert!(matches!(&tokens[2].kind,TokenKind::Word(v) if v=="_name"));
 }
}
