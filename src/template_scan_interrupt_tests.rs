//! Original deterministic interruption inside actual template segment scanning.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("template scanner native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("template scanner native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("template scanner native call")}
}
fn check(s:&str){let mut r=Runtime::for_capacity_test();r.execute(s,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());assert_eq!(r.call_depth,0);assert_eq!(r.eval_depth,0);}
#[test]
fn template_scan_interrupt_plain_and_continuation_segments_stop_before_invalid_tail(){
 let stop=ExecutionInterrupt::new();stop.cancel();
 for body in ["x".repeat(70_000),"\\\n".repeat(35_000)] {
  let source="`".to_owned()+&body+"\\xG`";
  for (deadline,interrupt,message) in [(None,Some(&stop),"cancelled"),(Some(Instant::now()-Duration::from_secs(1)),None,"deadline")] {
   let mut at=1;let e=template_literals::chunk(&source,&mut at,&mut 65_537,0,limits::REGRESSION_CAPACITIES.string_bytes,deadline,interrupt).err().unwrap();
   assert!(e.exception.is_none()&&e.message.contains(message),"{}",e.message);assert_eq!(at,65_537);
  }
 }
 check("if(`fresh${1}`!=='fresh1')throw 'fresh template';");
}
#[test]
fn template_scan_interrupt_braced_unicode_stop_is_observed_inside_escape(){
 let source="`\\u{".to_owned()+&"0".repeat(65_536)+"G}`";let stop=ExecutionInterrupt::new();stop.cancel();
 for (deadline,interrupt,message) in [(None,Some(&stop),"cancelled"),(Some(Instant::now()-Duration::from_secs(1)),None,"deadline")] {
  let mut at=1;let e=template_literals::chunk(&source,&mut at,&mut 65_537,0,limits::REGRESSION_CAPACITIES.string_bytes,deadline,interrupt).err().unwrap();assert!(e.exception.is_none()&&e.message.contains(message),"{}",e.message);assert_eq!(at,65_540);
 }
 check("if(`\\u{1F600}`.length!==2)throw 'fresh Unicode template';");
}
#[test]
fn template_scan_interrupt_head_middle_tail_and_normal_template_semantics(){
 let source="`a${1}b${2}c`";let mut work=MAX_REGEXP_WORK;let tokens=tokenize(source,&mut work).unwrap();
 assert!(matches!(&tokens[0].kind,TokenKind::Template(v,template_literals::Part::Head) if v=="a"));
 assert!(matches!(&tokens[2].kind,TokenKind::Template(v,template_literals::Part::Middle) if v=="b"));
 assert!(matches!(&tokens[4].kind,TokenKind::Template(v,template_literals::Part::Tail) if v=="c"));
 check(r#"function tag(p,x,y){if(!Object.isFrozen(p)||!Object.isFrozen(p.raw))throw 'frozen template';return p[0]+x+p[1]+y+p[2];}if(tag`a${1}b${2}c`!=='a1b2c'||`a${1}b${2}c`!=='a1b2c')throw 'tagged/plain';var prior;function identity(p){if(prior&&prior!==p)throw 'site identity';prior=p;return p.raw[0];}for(var i=0;i<2;i++){if(identity`a\nb`!=='a\\nb')throw 'raw text';}if(`a\
b`!=='ab')throw 'escaped continuation';"#);
}
#[test]
fn template_scan_interrupt_actual_entry_fatal_limits_and_fresh_generation(){
 let source="`fresh${1}tail`";let stop=ExecutionInterrupt::new();stop.cancel();let mut work=MAX_REGEXP_WORK;let cap=limits::REGRESSION_CAPACITIES;
 let e=tokenize_interruptible(source,&mut work,cap,None,Some(&stop)).err().unwrap();assert!(e.exception.is_none()&&e.message.contains("cancelled"));
 let mut at=1;let e=template_literals::chunk("`abc`",&mut at,&mut 65_536,0,2,None,None).err().unwrap();assert!(e.exception.is_none()&&e.message.contains("String limit"));
 let fresh=ExecutionInterrupt::new();let mut work=MAX_REGEXP_WORK;let (tokens,_)=tokenize_interruptible(source,&mut work,cap,None,Some(&fresh)).unwrap();assert!(matches!(&tokens[0].kind,TokenKind::Template(v,template_literals::Part::Head) if v=="fresh"));
 check("if(`fresh${1}tail`!=='fresh1tail')throw 'fresh generation';");
}

#[test]
fn template_scan_interrupt_preserves_pending_checkpoint_across_segments(){
 let source="padding`abc\\xG`";let stop=ExecutionInterrupt::new();stop.cancel();
 for (deadline,interrupt,message) in [(None,Some(&stop),"cancelled"),(Some(Instant::now()-Duration::from_secs(1)),None,"deadline")] {
  let mut at=8;let mut next=9;let e=template_literals::chunk(source,&mut at,&mut next,7,limits::REGRESSION_CAPACITIES.string_bytes,deadline,interrupt).err().unwrap();
  assert!(e.exception.is_none()&&e.message.contains(message),"{}",e.message);assert_eq!(at,9);
 }
 let mut at=8;let mut next=9;let (text,tail)=template_literals::chunk("padding`abc`",&mut at,&mut next,7,limits::REGRESSION_CAPACITIES.string_bytes,None,None).unwrap();assert_eq!(text,"abc");assert!(tail);assert_eq!(next,65_545);
}
