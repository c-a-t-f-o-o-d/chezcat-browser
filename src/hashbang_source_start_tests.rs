//! Original source-start hashbang and retained lexical-boundary witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("hashbang native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("hashbang native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("hashbang native call")}
}
struct EvalHost;
impl Host for EvalHost {
 fn get(&mut self,o:u32,k:&str)->Result<Value,String>{NoHost.get(o,k)}
 fn set(&mut self,o:u32,k:&str,v:Value)->Result<(),String>{NoHost.set(o,k,v)}
 fn call(&mut self,o:u32,k:&str,v:&[Value])->Result<Value,String>{NoHost.call(o,k,v)}
 fn allow_eval(&mut self)->Result<bool,String>{Ok(true)}
}
fn clean(r:&Runtime){assert!(r.transient_registration_is_empty());assert_eq!(r.call_depth,0);assert_eq!(r.eval_depth,0);}
#[test]
fn hashbang_source_start_all_line_terminators_keep_source_positions_and_values(){
 for line in ["\r\n","\r","\n","\u{2028}","\u{2029}"] {
  let prefix=format!("#!/usr/bin/env chezcat {{'/*😀{line}");let source=prefix.clone()+"var hash=42;hash;";let mut work=MAX_REGEXP_WORK;let tokens=tokenize(&source,&mut work).unwrap();assert_eq!(tokens[0].at(),prefix.len());assert!(tokens[0].newline());
  let mut runtime=Runtime::for_capacity_test();assert!(matches!(runtime.execute(&source,&mut NoHost).unwrap(),Value::Number(n) if n==42.0));clean(&runtime);
 }
 for source in ["#!","#! anything ' { /*",r"#! ignored\nthrow 1;"] {let mut work=MAX_REGEXP_WORK;let tokens=tokenize(source,&mut work).unwrap();assert_eq!(tokens.len(),1);assert!(matches!(tokens[0].kind,TokenKind::End));let mut runtime=Runtime::for_capacity_test();assert!(matches!(runtime.execute(source,&mut NoHost).unwrap(),Value::Undefined));clean(&runtime);}
}
#[test]
fn hashbang_source_start_misplacement_is_typed_early_syntax_without_prefix_effect(){
 for source in [" #!bad\n1;","\u{feff}#!bad\n1;","\n#!bad\n1;","/**/#!bad\n1;",";#!bad\n1;","#!first\n#!second\n1;","function f(){#!bad\n}"] {
  let mut work=MAX_REGEXP_WORK;let e=tokenize(source,&mut work).err().unwrap();assert!(matches!(e.exception.as_deref(),Some(Exception::Error("SyntaxError"))));
 }
 let mut runtime=Runtime::for_capacity_test();runtime.execute("var effect=0;",&mut NoHost).unwrap();assert!(runtime.execute("effect=1;#!bad\n",&mut NoHost).is_err());assert!(matches!(runtime.execute("effect;",&mut NoHost).unwrap(),Value::Number(n) if n==0.0));runtime.execute("#!fresh\neffect=2;",&mut NoHost).unwrap();assert!(matches!(runtime.execute("effect;",&mut NoHost).unwrap(),Value::Number(n) if n==2.0));clean(&runtime);
}
#[test]
fn hashbang_source_start_directive_regexp_function_source_and_dynamic_contexts(){
 let mut runtime=Runtime::for_capacity_test();runtime.execute("#!script\n'use strict';var failed=false;try{missingHashbangBinding=1;}catch(e){failed=e instanceof ReferenceError;}if(!failed||!/x/.test('x'))throw 'directive or regexp goal';function f(){return 7;}if(f.toString()!=='function f(){return 7;}')throw 'original function source';",&mut NoHost).unwrap();clean(&runtime);
 let inner="#!eval\n40+2;";runtime.execute(&format!("if(eval({inner:?})!==42)throw 'eval script';"),&mut EvalHost).unwrap();
 for body in ["#!body\nreturn 1;"," #!body\nreturn 1;"] {runtime.execute(&format!("var caught=false;try{{Function({body:?});}}catch(e){{caught=e instanceof SyntaxError;}}if(!caught)throw 'dynamic body boundary';"),&mut EvalHost).unwrap();}clean(&runtime);
}
#[test]
fn hashbang_source_start_existing_guards_and_fresh_generation(){
 let source="#!".to_owned()+&"x".repeat(70_000)+"\n1;";let cap=limits::REGRESSION_CAPACITIES;let stop=ExecutionInterrupt::new();stop.cancel();
 for (deadline,interrupt,message) in [(None,Some(&stop),"cancelled"),(Some(Instant::now()-Duration::from_secs(1)),None,"deadline")] {let mut work=MAX_REGEXP_WORK;let e=tokenize_interruptible(&source,&mut work,cap,deadline,interrupt).err().unwrap();assert!(e.exception.is_none()&&e.message.contains(message),"{}",e.message);}
 let mut work=MAX_REGEXP_WORK;let small=limits::Capacities{source_bytes:8,..cap};let e=tokenize_interruptible(&source,&mut work,small,None,None).err().unwrap();assert!(e.exception.is_none()&&e.message.contains("source limit"));
 let mut work=MAX_REGEXP_WORK;let small=limits::Capacities{tokens:0,..cap};let e=tokenize_interruptible("#!ok\n1;",&mut work,small,None,None).err().unwrap();assert!(e.exception.is_none()&&e.message.contains("token limit"));
 let mut work=MAX_REGEXP_WORK;let small=limits::Capacities{tokens:1,..cap};let e=tokenize_interruptible(";#!bad",&mut work,small,None,None).err().unwrap();assert!(e.exception.is_none()&&e.message.contains("token limit"));
 let fresh=ExecutionInterrupt::new();let mut work=MAX_REGEXP_WORK;let (tokens,_)=tokenize_interruptible(&source,&mut work,cap,None,Some(&fresh)).unwrap();assert!(matches!(tokens[0].kind,TokenKind::Number(n) if n==1.0));
}
