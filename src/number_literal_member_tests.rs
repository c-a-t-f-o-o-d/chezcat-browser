//! Original Number literal/member token boundaries and native-owner controls.
use super::*;
struct NoHost;
impl Host for NoHost{
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("Number member native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("Number member native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("Number member native call")}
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
fn number_literal_member_integer_fraction_exponent_radix_and_leading_dot(){
 check(r#"if(1..toString()!=='1'||1.2.toString()!=='1.2'||1e2.toString()!=='100'||1.e2.toString()!=='100'||.5.toString()!=='0.5'||0x10.toString()!=='16'||0o10.toString()!=='8'||0b10.toString()!=='2'||1 .toString()!=='1')throw 'ordinary Number member';if(1_2..toString()!=='12'||1.2_3.toString()!=='1.23'||0xA_B.toString()!=='171'||1n.toString()!=='1')throw 'separated/BigInt controls';"#);
}
#[test]
fn number_literal_member_exact_token_spans_and_original_lookahead_boundaries(){
 for(source,value,end)in[("1.._name",1.0,2),("1e2._name",100.0,3)]{
  let mut work=MAX_REGEXP_WORK;let tokens=tokenize(source,&mut work).unwrap();assert_eq!(tokens.len(),4);
  assert!(matches!(tokens[0].kind,TokenKind::Number(v) if v==value));assert_eq!((tokens[0].at(),tokens[0].end()),(0,end));
  assert!(matches!(tokens[1].kind,TokenKind::Punct(".")));assert_eq!((tokens[1].at(),tokens[1].end()),(end,end+1));
  assert!(matches!(&tokens[2].kind,TokenKind::Word(v) if v=="_name"));assert_eq!((tokens[2].at(),tokens[2].end()),(end+1,source.len()));assert!(matches!(tokens[3].kind,TokenKind::End));
 }
 check("if(1.._name!==undefined||1e2._name!==undefined)throw 'ordinary property boundary';");
}
#[test]
fn number_literal_member_live_owned_prototype_getter_method_and_restoration(){
 check(r#"var getterBefore=Object.getOwnPropertyDescriptor(Number.prototype,'_name');var methodBefore=Object.getOwnPropertyDescriptor(Number.prototype,'_member');var calls=0;try{Object.defineProperty(Number.prototype,'_name',{configurable:true,get:function(){calls++;return this.valueOf()+2;}});Object.defineProperty(Number.prototype,'_member',{configurable:true,value:function(){return this.valueOf();}});if(1.._name!==3||1e2._name!==102||calls!==2||1.2._member()!==1.2||0x10._member()!==16)throw 'live Number owner';}finally{if(getterBefore===undefined)delete Number.prototype._name;else Object.defineProperty(Number.prototype,'_name',getterBefore);if(methodBefore===undefined)delete Number.prototype._member;else Object.defineProperty(Number.prototype,'_member',methodBefore);}if(Object.getOwnPropertyDescriptor(Number.prototype,'_name')!==getterBefore||Object.getOwnPropertyDescriptor(Number.prototype,'_member')!==methodBefore)throw 'restore prototype';"#);
}
#[test]
fn number_literal_member_functions_strict_sloppy_original_source_and_asi(){
 let mut r=Runtime::for_capacity_test();r.execute(r#"function strict(){'use strict';return 1..toString();}function sloppy(){return 0x10.toString();}if(strict()!=='1'||sloppy()!=='16'||strict.toString().indexOf('1..toString()')<0||Function('return .5.toString();')()!=='0.5')throw 'functions/source';function asi(){return
 1..toString();}if(asi()!==undefined)throw 'ASI';if(/x/.test('x')!==true)throw 'regexp statement goal';"#,&mut EvalHost).unwrap();clean(&r);
}
#[test]
fn number_literal_member_invalid_adjacent_numbers_are_syntax_before_effects_and_recover(){
 let mut r=Runtime::for_capacity_test();r.execute("var marker=0;",&mut NoHost).unwrap();
 for source in ["1.2.3","1..2","0x10.2","1e2.3",".5.2","0o7.1","0b1.0"]{
  assert!(r.execute(&format!("marker=1;var value={source};"),&mut NoHost).is_err(),"{source}");clean(&r);r.execute("if(marker!==0)throw 'invalid prefix';",&mut NoHost).unwrap();
  let input=format!("var caught=undefined;try{{Function({:?});}}catch(e){{caught=e;}}if(!(caught instanceof SyntaxError))throw 'adjacent Number SyntaxError';",format!("return {source};"));r.execute(&input,&mut EvalHost).unwrap();clean(&r);
 }
 r.execute("if(1..toString()!=='1')throw 'fresh member recovery';",&mut NoHost).unwrap();clean(&r);
}
