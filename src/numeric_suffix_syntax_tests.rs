//! Original catchable numeric suffix errors and unsupported-feature boundaries.
use super::*;
struct NoHost;
impl Host for NoHost{
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("numeric suffix native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("numeric suffix native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("numeric suffix native call")}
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
fn syntax_cases(cases:&[&str]){
 let mut r=Runtime::for_capacity_test();r.execute("var marker=0;",&mut NoHost).unwrap();
 for source in cases{
  let mut work=MAX_REGEXP_WORK;let error=tokenize(source,&mut work).err().unwrap();assert!(matches!(error.exception.as_deref(),Some(Exception::Error("SyntaxError"))),"{source}: {}",error.message);
  assert!(r.execute(&format!("marker=1;var value={source};"),&mut NoHost).is_err());clean(&r);r.execute("if(marker!==0)throw 'invalid prefix executed';",&mut NoHost).unwrap();
  let input=format!("var caught=undefined;try{{Function({:?});}}catch(e){{caught=e;}}if(!(caught instanceof SyntaxError)||caught.name!=='SyntaxError')throw 'numeric suffix SyntaxError';",format!("return {source};"));r.execute(&input,&mut EvalHost).unwrap();clean(&r);
 }
 r.execute("if(1e2.toString()!=='100'||0x10.toString()!=='16')throw 'fresh numeric recovery';",&mut NoHost).unwrap();clean(&r);
}
#[test]
fn numeric_suffix_syntax_decimal_and_incomplete_exponent_are_catchable_before_effects(){
 syntax_cases(&["1foo","1e","1e+","1e-","1.toString","1.0name","1e2name",".5foo",r"1\u0061","1\u{200c}"]);
}
#[test]
fn numeric_suffix_syntax_radix_invalid_digits_and_letters_are_catchable(){
 syntax_cases(&["0x1G","0b12","0o78","0x1name","0XAfZ","0B10A","0O71A",r"0x1\u0061","0b1\u{200c}"]);
}
#[test]
fn numeric_suffix_syntax_radix_bigint_invalid_after_n_is_not_a_capability_failure(){
 syntax_cases(&["0x1nn","0b1n2","0o7nname","0XAn0",r"0x1n\u0061",r"0b1n\u{61}","0o7n\u{200c}","0xA_Bnn","0b1_0n2"]);
}
#[test]
fn numeric_suffix_syntax_valid_radix_bigint_stays_an_uncatchable_unsupported_feature(){
 for source in ["0x1n","0XAn","0o7n","0O7n","0b1n","0B1n","0xA_Bn"]{
  let mut work=MAX_REGEXP_WORK;let error=tokenize(source,&mut work).err().unwrap();assert!(error.exception.is_none()&&error.message.contains("Radix BigInt literals are not implemented"));
  let mut r=Runtime::for_capacity_test();r.execute("var caught=0;var marker=0;",&mut NoHost).unwrap();
  let input=format!("try{{Function({:?});}}catch(e){{caught++;}}marker=1;",format!("return {source};"));assert!(r.execute(&input,&mut EvalHost).is_err());clean(&r);
  r.execute("if(caught!==0||marker!==0)throw 'fatal feature boundary';if(123n!==BigInt(123)||0x10.toString()!=='16')throw 'fresh supported path';",&mut NoHost).unwrap();clean(&r);
 }
}
#[test]
fn numeric_suffix_syntax_valid_numbers_source_grammar_and_legacy_scope_remain_unchanged(){
 check(r#"if(1e+2!==100||0x1e+2!==32||0x10!==16||0o10!==8||0b10!==2||.5!==0.5||1_234.5_6!==1234.56||0xA_B!==171||1_000n!==1000n||0..toString()!=='0')throw 'valid numeric controls';if(Number('0x10')!==16||!Number.isNaN(Number('1foo'))||parseFloat('1foo')!==1)throw 'string conversion';"#);
 for source in ["01","00.1","01e2"]{
  let mut work=MAX_REGEXP_WORK;let error=tokenize(source,&mut work).err().unwrap();assert!(error.exception.is_none()&&error.message.contains("Legacy leading-zero number literals are not supported"));
 }
}
