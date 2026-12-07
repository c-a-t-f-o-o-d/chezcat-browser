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
fn numeric_suffix_syntax_valid_radix_bigint_is_exact_and_not_a_number(){
 for (source,expected) in [("0x1n","1"),("0XAn","10"),("0o7n","7"),("0O7n","7"),("0b1n","1"),("0B1n","1"),("0xA_Bn","171")]{
  let mut work=MAX_REGEXP_WORK;let tokens=tokenize(source,&mut work).unwrap();assert!(matches!(&tokens[0].kind,TokenKind::BigInt(v) if v.as_ref()==expected));
  let mut r=Runtime::for_capacity_test();let input=format!("var value=Function({:?})();if(typeof value!=='bigint'||value.toString()!=={:?})throw 'exact BigInt boundary';",format!("return {source};"),expected);r.execute(&input,&mut EvalHost).unwrap();clean(&r);
  r.execute("if(123n!==BigInt(123)||0x10.toString()!=='16')throw 'fresh supported path';",&mut NoHost).unwrap();clean(&r);
 }
}
#[test]
fn numeric_suffix_syntax_valid_modern_and_legacy_numbers_retain_invalid_suffix_controls(){
 check(r#"if(1e+2!==100||0x1e+2!==32||0x10!==16||0o10!==8||0b10!==2||.5!==0.5||1_234.5_6!==1234.56||0xA_B!==171||1_000n!==1000n||0..toString()!=='0')throw 'valid numeric controls';if(Number('0x10')!==16||!Number.isNaN(Number('1foo'))||parseFloat('1foo')!==1)throw 'string conversion';"#);
 // Legacy integer support replaces the former unsupported-syntax refusal;
 // invalid legacy fractions/exponents still fail as catchable SyntaxError.
 check("if(01!==1||077!==63||08!==8)throw 'legacy numeric values';");
 syntax_cases(&["01e2"]);
 // 00.1 has two valid numeric tokens, so adjacency fails in the parser.
 let mut work=MAX_REGEXP_WORK;let tokens=tokenize("00.1",&mut work).unwrap();
 assert!(matches!(tokens[0].kind,TokenKind::Number(n) if n==0.0));
 assert!(matches!(tokens[1].kind,TokenKind::Number(n) if n==0.1));
 let mut runtime=Runtime::for_capacity_test();runtime.execute("var effect=0;",&mut NoHost).unwrap();
 assert!(runtime.execute("effect=1;var value=00.1;",&mut NoHost).is_err());clean(&runtime);
 runtime.execute("if(effect!==0)throw 'legacy adjacency prefix';var caught=false;try{Function('return 00.1;');}catch(e){caught=e instanceof SyntaxError;}if(!caught)throw 'legacy adjacency SyntaxError';",&mut EvalHost).unwrap();clean(&runtime);
}
