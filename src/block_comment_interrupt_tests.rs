//! Original multiline-comment grammar and cooperative interruption witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("comment native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("comment native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("comment native call")}
}
struct EvalHost;
impl Host for EvalHost {
 fn allow_eval(&mut self)->Result<bool,String>{Ok(true)}
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("comment native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("comment native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("comment native call")}
}
fn check_eval(s:&str){let mut r=Runtime::for_capacity_test();r.execute(s,&mut EvalHost).unwrap();assert!(r.transient_registration_is_empty());assert_eq!(r.call_depth,0);assert_eq!(r.eval_depth,0);}
fn check(s:&str){let mut r=Runtime::for_capacity_test();r.execute(s,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());assert_eq!(r.call_depth,0);assert_eq!(r.eval_depth,0);}
#[test]
fn block_comment_interrupt_running_scan_stops_before_unterminated_syntax(){
 let source="/*".to_owned()+&"x".repeat(70_000);let stop=ExecutionInterrupt::new();stop.cancel();
 for (deadline,interrupt,message) in [(None,Some(&stop),"cancelled"),(Some(Instant::now()-Duration::from_secs(1)),None,"deadline")] {
  let mut at=0;let mut next=65_536;let mut newline=false;let e=block_comment(&source,&mut at,&mut next,&mut newline,deadline,interrupt).err().unwrap();assert!(e.exception.is_none()&&e.message.contains(message),"{}",e.message);assert_eq!(at,65_536);
 }
 check("/* fresh */if(1!==1)throw 'fresh';");
}
#[test]
fn block_comment_interrupt_pending_checkpoint_and_first_terminator(){
 let source="padding/*abc*/tail";let stop=ExecutionInterrupt::new();stop.cancel();
 for (deadline,interrupt,message) in [(None,Some(&stop),"cancelled"),(Some(Instant::now()-Duration::from_secs(1)),None,"deadline")] {
  let mut at=7;let mut next=10;let mut newline=false;let e=block_comment(source,&mut at,&mut next,&mut newline,deadline,interrupt).err().unwrap();assert!(e.exception.is_none()&&e.message.contains(message),"{}",e.message);assert_eq!(at,10);
 }
 let mut at=7;let mut next=10;let mut newline=true;block_comment(source,&mut at,&mut next,&mut newline,None,None).unwrap();assert_eq!(&source[at..],"tail");assert_eq!(next,65_546);assert!(newline);
 let mut at=0;let mut next=65_536;let mut newline=false;block_comment("/* /* nested */next*/",&mut at,&mut next,&mut newline,None,None).unwrap();assert_eq!(at,15);assert!(!newline);
}
#[test]
fn block_comment_interrupt_line_terminators_preserve_restricted_productions(){
 for line in ["\r\n","\r","\n","\u{2028}","\u{2029}"] {
  check(&format!("function f(){{return/*{line}*/42;}}if(f()!==undefined)throw 'return boundary';var x=1,y=2;x/*{line}*/++y;if(x!==1||y!==3)throw 'postfix boundary';"));
  let inner=format!("throw/*{line}*/1;");check_eval(&format!("var caught=false;try{{Function({inner:?});}}catch(e){{caught=e instanceof SyntaxError;}}if(!caught)throw 'throw boundary';"));
  let source=format!("a/*{line}*/b");let mut work=MAX_REGEXP_WORK;let tokens=tokenize(&source,&mut work).unwrap();assert!(tokens[1].newline());
 }
 check("function f(){return/* no line */42;}if(f()!==42)throw 'same line';var x=1;x/**/++;if(x!==2)throw 'same line postfix';");
}
#[test]
fn block_comment_interrupt_unterminated_is_early_and_fresh_entry_recovers(){
 check_eval("var effect=0,caught=false;try{Function(\"effect=1;/* unterminated\");}catch(e){caught=e instanceof SyntaxError;}if(!caught||effect!==0)throw 'early comment error';");
 let mut runtime=Runtime::for_capacity_test();runtime.execute("var effect=0;",&mut NoHost).unwrap();let e=runtime.execute("effect=1;/* unterminated",&mut NoHost).err().unwrap();assert!(e.exception.is_some());assert!(e.message.contains("Unterminated block comment"));assert!(matches!(runtime.execute("effect;",&mut NoHost).unwrap(),Value::Number(n) if n==0.0));assert!(runtime.transient_registration_is_empty());runtime.execute("/* fresh */effect=2;",&mut NoHost).unwrap();assert!(matches!(runtime.execute("effect;",&mut NoHost).unwrap(),Value::Number(n) if n==2.0));
 let stop=ExecutionInterrupt::new();stop.cancel();let cap=limits::REGRESSION_CAPACITIES;let mut work=MAX_REGEXP_WORK;let e=tokenize_interruptible("/**/1",&mut work,cap,None,Some(&stop)).err().unwrap();assert!(e.exception.is_none()&&e.message.contains("cancelled"));
 let mut work=MAX_REGEXP_WORK;let fresh=ExecutionInterrupt::new();tokenize_interruptible("/**/1",&mut work,cap,None,Some(&fresh)).unwrap();
}
