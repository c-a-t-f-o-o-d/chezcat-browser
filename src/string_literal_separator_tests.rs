//! Original raw LS/PS string data, continuation and outer-line witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("string literal native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("string literal native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("string literal native call")}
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
fn string_literal_separator_raw_both_quotes_exact_utf16_and_surrogate_neighbors(){
 for separator in ['\u{2028}','\u{2029}'] {for quote in ['\'','"'] {
  let text=format!("a{separator}b");let literal=format!("{quote}{text}{quote}");let mut work=MAX_REGEXP_WORK;let tokens=tokenize(&literal,&mut work).unwrap();assert!(matches!(&tokens[0].kind,TokenKind::String(v) if v==&text));
  check(&format!("var v={literal};if(v.length!==3||v.charCodeAt(0)!==97||v.charCodeAt(1)!=={}||v.charCodeAt(2)!==98||v!==String.fromCharCode(97,{},98))throw 'raw separator UTF16';",separator as u32,separator as u32));
  check(&format!("var v={quote}\\ud800{separator}\\udc00{quote};if(v.length!==3||v.charCodeAt(0)!==55296||v.charCodeAt(1)!=={}||v.charCodeAt(2)!==56320)throw 'unpaired neighbors';",separator as u32));
 }}
}
#[test]
fn string_literal_separator_escaped_continuation_is_empty_raw_separator_is_data(){
 for separator in ["\n","\r","\r\n","\u{2028}","\u{2029}"] {for quote in ['\'','"'] {
  let literal=format!("{quote}a\\{separator}b{quote}");check(&format!("if({literal}!=='ab')throw 'continuation empty';"));
 }}
 check("if('a\\u2028b'.length!==3||'a\\u2029b'.charCodeAt(1)!==8233||'a\\nb'.charCodeAt(1)!==10||'a\\rb'.charCodeAt(1)!==13)throw 'escaped controls';");
}
#[test]
fn string_literal_separator_functions_strict_sloppy_original_source_and_keys(){
 for separator in ['\u{2028}','\u{2029}'] {
  let literal=format!("'a{separator}b'");let source=format!("function strict(){{'use strict';return {literal};}}function sloppy(){{return {literal};}}var dynamic=Function({:?})();if(strict()!==dynamic||sloppy()!==dynamic||dynamic.charCodeAt(1)!=={}||strict.toString().indexOf(String.fromCharCode({}))<0)throw 'source/functions';var o={{{literal}:7}};var {{{literal}:v}}=o;class C{{{literal}(){{return 9;}}}}if(v!==7||o[dynamic]!==7||new C()[dynamic]()!==9)throw 'canonical keys';",format!("return {literal};"),separator as u32,separator as u32);
  let mut r=Runtime::for_capacity_test();r.execute(&source,&mut EvalHost).unwrap();clean(&r);
 }
}
#[test]
fn string_literal_separator_forbidden_lf_cr_syntax_precedes_effects_and_recovers(){
 let mut r=Runtime::for_capacity_test();r.execute("var marker=0;",&mut NoHost).unwrap();
 for separator in ["\n","\r","\r\n"] {for quote in ['\'','"'] {
  let literal=format!("{quote}a{separator}b{quote}");let mut work=MAX_REGEXP_WORK;let e=tokenize(&literal,&mut work).err().unwrap();assert!(matches!(e.exception.as_deref(),Some(Exception::Error("SyntaxError"))));
  assert!(r.execute(&format!("marker=1;var bad={literal};"),&mut NoHost).is_err());clean(&r);
  let s=format!("var caught=undefined;try{{Function({:?});}}catch(e){{caught=e;}}if(!(caught instanceof SyntaxError)||marker!==0)throw 'forbidden raw line';",format!("return {literal};"));r.execute(&s,&mut EvalHost).unwrap();clean(&r);
 }}
 r.execute("if('a\u{2028}b'.length!==3)throw 'fresh raw string';",&mut NoHost).unwrap();clean(&r);
}
#[test]
fn string_literal_separator_outside_quotes_preserves_asi_comments_and_regexp_lines(){
 for separator in ['\u{2028}','\u{2029}'] {
  check(&format!("function f(){{return{separator}'x';}}function g(){{return 'a{separator}b';}}if(f()!==undefined||g().length!==3)throw 'ASI boundary';var n=1;//comment{separator}n=2;if(n!==2)throw 'comment boundary';"));
  for source in [format!("throw{separator}1;"),format!("/a{separator}b/;")] {
   let mut r=Runtime::for_capacity_test();let input=format!("var caught=undefined;try{{Function({source:?});}}catch(e){{caught=e;}}if(!(caught instanceof SyntaxError))throw 'outer parse-time line rejection';");r.execute(&input,&mut EvalHost).unwrap();clean(&r);r.execute("if('a\u{2029}b'.charCodeAt(1)!==8233)throw 'fresh outside line';",&mut NoHost).unwrap();clean(&r);
  }
 }
}
#[test]
fn string_literal_separator_real_payload_storage_deadline_interrupt_and_recovery(){
 let source="'a\u{2028}b'";let mut cap=limits::REGRESSION_CAPACITIES;cap.string_bytes=4;let mut work=MAX_REGEXP_WORK;let e=tokenize_with_capacity(source,&mut work,cap).err().unwrap();assert!(e.exception.is_none()&&e.message.contains("String limit"));
 cap.string_bytes=5;let mut work=MAX_REGEXP_WORK;tokenize_with_capacity(source,&mut work,cap).unwrap();
 cap.compilation_bytes=source.len()*2+size_of::<Token>();let mut work=MAX_REGEXP_WORK;let e=tokenize_with_capacity(source,&mut work,cap).err().unwrap();assert!(e.exception.is_none()&&e.message.contains("compilation storage"));
 let cap=limits::REGRESSION_CAPACITIES;let interrupt=ExecutionInterrupt::new();interrupt.cancel();let mut work=MAX_REGEXP_WORK;let e=tokenize_interruptible(source,&mut work,cap,None,Some(&interrupt)).err().unwrap();assert!(e.message.contains("cancelled")&&e.exception.is_none());
 let mut work=MAX_REGEXP_WORK;let e=tokenize_interruptible(source,&mut work,cap,Some(Instant::now()-Duration::from_secs(1)),None).err().unwrap();assert!(e.message.contains("deadline")&&e.exception.is_none());
 let fresh=ExecutionInterrupt::new();let mut work=MAX_REGEXP_WORK;tokenize_interruptible(source,&mut work,cap,None,Some(&fresh)).unwrap();check("if('a\u{2028}b'.charCodeAt(1)!==8232)throw 'fresh literal';");
}

#[test]
fn string_literal_separator_running_scan_stop_and_deadline_before_invalid_tail(){
 // Real browser capacities, not raised production limits. If in-token polls
 // disappear, the raw LF sentinel produces SyntaxError instead of either
 // requested fatal interruption. Error location distinguishes entry refusal.
 let source=Arc::<str>::from("'\u{2028}".to_owned()+&"x".repeat(8*1024*1024-16)+"\n'");
 let mut stopped_inside=false;
 for delay in [2,8,32] {
  let stop=ExecutionInterrupt::new();let worker_stop=stop.clone();let source=source.clone();
  let (started,running)=std::sync::mpsc::channel();
  let worker=std::thread::spawn(move || {
   started.send(()).unwrap();let mut work=MAX_REGEXP_WORK;
   let e=tokenize_interruptible(&source,&mut work,limits::BROWSER_CAPACITIES,None,Some(&worker_stop)).err().unwrap();
   (e.message,e.exception.is_none(),e.location.map(|p|(p.line,p.column)))
  });
  let ready=running.recv_timeout(Duration::from_secs(5));
  std::thread::sleep(Duration::from_millis(delay));stop.cancel();
  let (message,fatal,location)=worker.join().unwrap();assert!(ready.is_ok());
  assert!(fatal&&message.contains("cancelled"),"{message}");
  if location.is_none(){continue;} // Only retry a proven pre-entry refusal.
  assert!(matches!(location,Some((2,column)) if column>1));stopped_inside=true;break;
 }
 assert!(stopped_inside,"No actual in-string Stop observation in bounded attempts");
 let mut expired_inside=false;
 for delay in [2,8,32] {
  let mut work=MAX_REGEXP_WORK;
  let e=tokenize_interruptible(&source,&mut work,limits::BROWSER_CAPACITIES,Some(Instant::now()+Duration::from_millis(delay)),None).err().unwrap();
  assert!(e.exception.is_none()&&e.message.contains("deadline"),"{}",e.message);
  let location=e.location.unwrap();if (location.line,location.column)==(1,1){continue;}
  assert!(location.line==2&&location.column>1);expired_inside=true;break;
 }
 assert!(expired_inside,"No actual in-string deadline observation in bounded attempts");
 check("if('a\u{2028}b'.length!==3)throw 'fresh job after running scan';");
}
