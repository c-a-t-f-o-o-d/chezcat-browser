//! Original selected decimal BigInt literal, boundary and parser-route witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("decimal literal must not read native state")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("decimal literal must not write native state")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("decimal literal must not call native state")}
}
struct EvalHost;
impl Host for EvalHost {
 fn get(&mut self,o:u32,k:&str)->Result<Value,String>{NoHost.get(o,k)}
 fn set(&mut self,o:u32,k:&str,v:Value)->Result<(),String>{NoHost.set(o,k,v)}
 fn call(&mut self,o:u32,k:&str,v:&[Value])->Result<Value,String>{NoHost.call(o,k,v)}
 fn allow_eval(&mut self)->Result<bool,String>{Ok(true)}
}
fn check_eval(s:&str){let mut r=Runtime::for_capacity_test();r.execute(s,&mut EvalHost).unwrap();clean(&r);}
fn clean(r:&Runtime){assert!(r.transient_registration_is_empty());assert_eq!(r.call_depth,0);assert_eq!(r.eval_depth,0);}
fn check(s:&str){let mut r=Runtime::for_capacity_test();r.execute(s,&mut NoHost).unwrap();clean(&r);}
#[test]
fn decimal_bigint_literal_exact_value_zero_large_and_scalar_controls(){
 check(r#"if(typeof 0n!=='bigint'||0n!==BigInt(0)||1n!==BigInt(1)||9007199254740993n!==BigInt('9007199254740993')||1234567890123456789012345678901234567890n.toString()!=='1234567890123456789012345678901234567890'||1n===1)throw 'exact BigInt';if(123!==123||0x10!==16||0o10!==8||0b10!==2||1.25!==1.25||1e2!==100||.5!==0.5)throw 'Number controls';var wrapped=Object(9007199254740993n);if(BigInt.prototype.valueOf.call(wrapped)!==9007199254740993n)throw 'genuine literal wrapper';"#);
}
#[test]
fn decimal_bigint_literal_strict_sloppy_functions_templates_and_lexical_goal(){
 check_eval(r#"function strict(){'use strict';return 12345678901234567890n;}function sloppy(){return 12345678901234567890n;}if(strict()!==sloppy()||Function('return 17n;')()!==17n||`${9007199254740993n}`!=='9007199254740993')throw 'function/template';if(false){1n / 2n;}var value=1n;if(/x/.test('x')!==true||value!==BigInt(1))throw 'regexp after statement';function asi(){return
  99n;}if(asi()!==undefined)throw 'ASI';if((function(){return 42n;}).toString().indexOf('42n')<0)throw 'original function source';"#);
}
#[test]
fn decimal_bigint_literal_object_class_accessors_and_binding_pattern_keys(){
 check(r#"var o={0n:'zero',9007199254740993n:'exact',get 2n(){return 'getter';},3n(){return 'method';}};if(o['0']!=='zero'||o['9007199254740993']!=='exact'||o[2]!=='getter'||o[3]()!=='method'||Object.hasOwn(o,'9007199254740992'))throw 'object keys';var {9007199254740993n: picked,0n:zero}=o;if(picked!=='exact'||zero!=='zero')throw 'binding keys';class C{9007199254740993n(){return 'exact';}get 2n(){return 'getter';}static 0n(){return 'static';}}var c=new C();if(c['9007199254740993']()!=='exact'||c[2]!=='getter'||C[0]()!=='static')throw 'class keys';"#);
}
#[test]
fn decimal_bigint_literal_invalid_suffix_forms_never_execute_valid_prefix(){
 let mut r=Runtime::for_capacity_test();r.execute("var marker=0;",&mut NoHost).unwrap();
 for invalid in ["00n","01n","1nn","1nname","1n0",r"1n\u0061","1n\u{61}","1n\u{200c}","1n.2","1.0n","1e3n","1e+3n",".1n"]{
  let source=format!("marker=1;var bad={invalid};");assert!(r.execute(&source,&mut NoHost).is_err(),"{invalid}");clean(&r);r.execute("if(marker!==0)throw 'invalid prefix executed';",&mut NoHost).unwrap();
 }
 r.execute("if(123n!==BigInt(123))throw 'fresh literal';",&mut NoHost).unwrap();clean(&r);
}
#[test]
fn decimal_bigint_literal_real_payload_and_compilation_admission(){
 let source="1".repeat(128)+"n";let mut cap=limits::REGRESSION_CAPACITIES;let mut budget=MAX_REGEXP_WORK;cap.string_bytes=127;let e=tokenize_with_capacity(&source,&mut budget,cap).err().unwrap();assert!(e.exception.is_none()&&e.message.contains("BigInt literal payload"));
 cap=limits::REGRESSION_CAPACITIES;cap.compilation_bytes=source.len()*2+127;let mut budget=MAX_REGEXP_WORK;let e=tokenize_with_capacity(&source,&mut budget,cap).err().unwrap();assert!(e.exception.is_none()&&e.message.contains("compilation storage"));
 let mut budget=MAX_REGEXP_WORK;let tokens=tokenize(&source,&mut budget).unwrap();assert!(matches!(&tokens[0].kind,TokenKind::BigInt(v) if v.as_ref()==&source[..128]));assert!(matches!(tokens[1].kind,TokenKind::End));
 let mut r=Runtime::for_capacity_test();r.execute("if(1n!==BigInt(1))throw 'fresh source';",&mut NoHost).unwrap();clean(&r);
}

#[test]
fn decimal_bigint_literal_keys_admit_before_owned_copy(){
 for source in ["var o={12345n:1};","var {12345n:v}={};","class C{12345n(){}}"] {
  let mut r=Runtime::for_capacity_test();let cap=r.limits.capacity.property_bytes;r.limits.capacity.property_bytes=4;
  let e=r.execute(source,&mut NoHost).unwrap_err();assert!(e.contains("Property-name limit reached for a BigInt literal."),"{e}");clean(&r);
  r.limits.capacity.property_bytes=cap;r.execute("if(({12345n:1})['12345']!==1)throw 'fresh key';",&mut NoHost).unwrap();clean(&r);
 }
}

#[test]
fn decimal_bigint_literal_invalid_forms_are_catchable_syntax_errors(){
 let mut r=Runtime::for_capacity_test();r.execute(r#"for(var source of ['00n','01n','1nn','1nname','1n0','1n\\u0061','1n\\u{61}','1n.2','1.0n','1e3n','1e+3n','.1n']){var caught=undefined;try{Function('return '+source+';');}catch(e){caught=e;}if(!(caught instanceof SyntaxError))throw 'decimal BigInt SyntaxError';}"#,&mut EvalHost).unwrap();clean(&r);
}

#[test]
fn decimal_bigint_separator_exact_values_and_canonical_keys(){
 check(r#"if(typeof 1_000n!=='bigint'||1_000n!==1000n||9_007_199_254_740_993n.toString()!=='9007199254740993'||1_2_3_4_5n!==12345n)throw 'separated exact';var o={9_007_199_254_740_993n:'exact',get 1_2n(){return 'getter';}};var {9_007_199_254_740_993n:v}=o;if(v!=='exact'||o['12']!=='getter'||Object.hasOwn(o,'9_007_199_254_740_993'))throw 'canonical object/binding';class C{1_2n(){return 12;}static 3_4n(){return 34;}}if(new C()['12']()!==12||C['34']()!==34)throw 'canonical class';"#);
}
#[test]
fn decimal_bigint_separator_functions_source_and_lexical_goal(){
 check_eval(r#"function strict(){'use strict';return 1_234n;}function sloppy(){return 1_234n;}if(strict()!==1234n||sloppy()!==1234n||strict.toString().indexOf('1_234n')<0||Function('return 9_007_199_254_740_993n;')()!==9007199254740993n)throw 'source/function';if(false){1_0n / 2n;}if(`${1_234n}`!=='1234')throw 'template';function asi(){return
  1_234n;}if(asi()!==undefined)throw 'ASI';if(1!==1||1e2!==100||.25!==0.25||0x10!==16||0o10!==8||0b10!==2)throw 'Number controls';"#);
}
#[test]
fn decimal_bigint_separator_invalid_grammar_syntax_and_no_prefix_execution(){
 let mut r=Runtime::for_capacity_test();r.execute("var marker=0;",&mut NoHost).unwrap();
 for invalid in ["1__0n","1_n","0_0n","0_1n","00_1n","01_2n","1_2nn","1_2n0","1_2nname",r"1_2n\u0061","1_2n.0","1.2_3n","1_2.3n","1e2_3n",".1_2n","1_2e+3_4n"] {
  let source=format!("marker=1;var bad={invalid};");assert!(r.execute(&source,&mut NoHost).is_err(),"{invalid}");clean(&r);r.execute("if(marker!==0)throw 'invalid prefix';",&mut NoHost).unwrap();
 }
 check_eval(r#"for(var source of ['1__0n','1_n','0_0n','0_1n','00_1n','01_2n','1_2nn','1_2n0','1_2nname','1_2n\\u0061','1.2_3n','1_2.3n','1e2_3n','.1_2n','1_2e+3_4n']){var caught=undefined;try{Function('return '+source+';');}catch(e){caught=e;}if(!(caught instanceof SyntaxError))throw 'separator SyntaxError';}"#);
 r.execute("if(1_234n!==1234n)throw 'recovery';",&mut NoHost).unwrap();clean(&r);
}
#[test]
fn decimal_bigint_separator_payload_workspace_and_recovery(){
 let source="1_".repeat(127)+"1n";
 let mut cap=limits::REGRESSION_CAPACITIES;cap.string_bytes=127;let mut budget=MAX_REGEXP_WORK;
 let e=tokenize_with_capacity(&source,&mut budget,cap).err().unwrap();assert!(e.message.contains("BigInt literal payload"));
 cap=limits::REGRESSION_CAPACITIES;
 // The final 128-byte Arc would fit; its simultaneous 128-byte staging
 // allocation must also be admitted before either payload is materialized.
 cap.compilation_bytes=source.len()*2+size_of::<Token>()+128+2*size_of::<usize>()+127;
 let mut budget=MAX_REGEXP_WORK;let e=tokenize_with_capacity(&source,&mut budget,cap).err().unwrap();assert!(e.exception.is_none()&&e.message.contains("compilation storage"));
 cap.string_bytes=128;cap.compilation_bytes+=1;
 let mut budget=MAX_REGEXP_WORK;let tokens=tokenize_with_capacity(&source,&mut budget,cap).unwrap();assert!(matches!(&tokens[0].kind,TokenKind::BigInt(v) if v.as_ref()=="1".repeat(128)));assert!(matches!(tokens[1].kind,TokenKind::End));
 check("if(1_234n!==1234n)throw 'fresh recovery';");
}
#[test]
fn decimal_bigint_separator_static_key_limits_use_canonical_digits(){
 for source in ["var o={1_2_3_4_5n:1};","var {1_2_3_4_5n:v}={};","class C{1_2_3_4_5n(){}}"] {
  let mut r=Runtime::for_capacity_test();let cap=r.limits.capacity.property_bytes;r.limits.capacity.property_bytes=4;
  let e=r.execute(source,&mut NoHost).unwrap_err();assert!(e.contains("Property-name limit reached for a BigInt literal."),"{e}");clean(&r);
  let mut exact=limits::REGRESSION_CAPACITIES;exact.property_bytes=5;let mut work=MAX_REGEXP_WORK;
  Parser::parse_context_with_capacity(source,&mut work,false,0,exact,limits::REGRESSION_HEAP).unwrap();
  r.limits.capacity.property_bytes=cap;r.execute(source,&mut NoHost).unwrap();clean(&r);
  r.limits.capacity.property_bytes=cap;r.execute("if(({1_2_3_4_5n:1})['12345']!==1)throw 'fresh key';",&mut NoHost).unwrap();clean(&r);
 }
}

#[test]
fn decimal_bigint_separator_number_member_boundary_preserves_distinct_tokens(){
 for source in ["1.._name","1e2._name"] {
  let mut budget=MAX_REGEXP_WORK;let tokens=tokenize(source,&mut budget).unwrap();
  assert!(matches!(tokens[0].kind,TokenKind::Number(_)));
  assert!(matches!(tokens[1].kind,TokenKind::Punct(".")));
  assert!(matches!(&tokens[2].kind,TokenKind::Word(v) if v=="_name"));
  assert!(matches!(tokens[3].kind,TokenKind::End));
 }
}
