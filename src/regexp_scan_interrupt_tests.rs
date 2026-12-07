//! Original deterministic interruption inside actual RegExp literal scanning.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("regexp scanner native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("regexp scanner native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("regexp scanner native call")}
}
fn clean(r:&Runtime){assert!(r.transient_registration_is_empty());assert_eq!(r.call_depth,0);assert_eq!(r.eval_depth,0);}
fn check(s:&str){let mut r=Runtime::for_capacity_test();r.execute(s,&mut NoHost).unwrap();clean(&r);}
#[test]
fn regexp_scan_interrupt_pattern_and_flags_stop_before_invalid_tail(){
 let stop=ExecutionInterrupt::new();stop.cancel();
 for source in ["/".to_owned()+&"x".repeat(70_000),"/x/".to_owned()+&"g".repeat(70_000)+r"\u0069"] {
  for (deadline,interrupt,message) in [(None,Some(&stop),"cancelled"),(Some(Instant::now()-Duration::from_secs(1)),None,"deadline")] {
   let mut at=0;let mut next=65_536;let mut work=MAX_REGEXP_WORK;let before=work;let e=regexp_literal(&source,&mut at,&mut work,&mut next,deadline,interrupt).err().unwrap();assert!(e.exception.is_none()&&e.message.contains(message),"{}",e.message);assert_eq!(at,65_536);assert_eq!(work,before);let loc=e.location.unwrap();assert_eq!((loc.line,loc.column),(1,65_537));
  }
 }
 check("if(!/fresh/i.test('FRESH'))throw 'fresh regexp';");
}
#[test]
fn regexp_scan_interrupt_nearby_pending_pattern_and_flag_boundaries(){
 let stop=ExecutionInterrupt::new();stop.cancel();
 for (source,start,pending) in [(r"padding/abc\xG",7,9),(r"padding/x/gggg\u0069",7,11)] {
  for (deadline,interrupt,message) in [(None,Some(&stop),"cancelled"),(Some(Instant::now()-Duration::from_secs(1)),None,"deadline")] {
   let mut at=start;let mut next=pending;let mut work=MAX_REGEXP_WORK;let e=regexp_literal(source,&mut at,&mut work,&mut next,deadline,interrupt).err().unwrap();assert!(e.exception.is_none()&&e.message.contains(message));assert_eq!(at,pending);
  }
 }
 let mut at=7;let mut next=9;let mut work=MAX_REGEXP_WORK;regexp_literal("padding/abc/g;",&mut at,&mut work,&mut next,None,None).unwrap();assert_eq!(at,13);assert_eq!(next,65_545);assert!(work<MAX_REGEXP_WORK);
}
#[test]
fn regexp_scan_interrupt_delimiters_classes_flags_metadata_and_division(){
 let expected=r"[a\/]+\/x";check(&format!(r"var r=/[a/]+\/x/gim;if(r.source!=={expected:?}||r.flags!=='gim'||!r.test('A//x'))throw 'class escape metadata';var v=12/3/2;if(v!==2)throw 'division goal';if(true)/x/.test('x');if(!/x/.test('x'))throw 'statement regexp goal';"));
 for source in [r"/x/gg",r"/x/z",r"/x/uv",r"/x/\u0069","/a\nb/","/a\rb/","/a\u{2028}b/","/a\u{2029}b/","/[a/"] {let mut work=MAX_REGEXP_WORK;let e=tokenize(source,&mut work).err().unwrap();assert!(matches!(e.exception.as_deref(),Some(Exception::Error("SyntaxError"))),"{}",e.message);}
}
#[test]
fn regexp_scan_interrupt_early_errors_actual_entry_guards_and_fresh_generation(){
 let mut runtime=Runtime::for_capacity_test();runtime.execute("var effect=0;",&mut NoHost).unwrap();assert!(runtime.execute("effect=1;/x/gg;",&mut NoHost).is_err());assert!(matches!(runtime.execute("effect;",&mut NoHost).unwrap(),Value::Number(n) if n==0.0));runtime.execute("if(!/fresh/i.test('FRESH'))throw 'recovery';",&mut NoHost).unwrap();clean(&runtime);
 let stop=ExecutionInterrupt::new();stop.cancel();let cap=limits::REGRESSION_CAPACITIES;let mut work=MAX_REGEXP_WORK;let e=tokenize_interruptible("/x/",&mut work,cap,None,Some(&stop)).err().unwrap();assert!(e.exception.is_none()&&e.message.contains("cancelled"));let mut work=MAX_REGEXP_WORK;let small=limits::Capacities{source_bytes:2,..cap};let e=tokenize_interruptible("/x/",&mut work,small,None,None).err().unwrap();assert!(e.exception.is_none()&&e.message.contains("source limit"));let fresh=ExecutionInterrupt::new();let mut work=MAX_REGEXP_WORK;tokenize_interruptible("/x/",&mut work,cap,None,Some(&fresh)).unwrap();
}

#[test]
fn regexp_scan_interrupt_pending_boundary_before_compile_or_unterminated_error(){
 let stop=ExecutionInterrupt::new();stop.cancel();
 for (source,pending) in [("/x/",3),("/x/g;",4),("/xx",3)] {
  for (deadline,interrupt,message) in [(None,Some(&stop),"cancelled"),(Some(Instant::now()-Duration::from_secs(1)),None,"deadline")] {
   let mut at=0;let mut next=pending;let mut work=MAX_REGEXP_WORK;let e=regexp_literal(source,&mut at,&mut work,&mut next,deadline,interrupt).err().unwrap();assert!(e.exception.is_none()&&e.message.contains(message),"{}",e.message);assert_eq!(at,pending);assert_eq!(work,MAX_REGEXP_WORK);
  }
 }
 for (source,pending) in [("/x/",3),("/x/g;",4)] {let mut at=0;let mut next=pending;let mut work=MAX_REGEXP_WORK;regexp_literal(source,&mut at,&mut work,&mut next,None,None).unwrap();assert_eq!(at,pending);assert_eq!(next,pending+65_536);assert!(work<MAX_REGEXP_WORK);}
}
