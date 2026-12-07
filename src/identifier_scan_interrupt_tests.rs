//! Original deterministic interruption inside actual identifier scanning.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("identifier native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("identifier native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("identifier native call")}
}
fn clean(r:&Runtime){assert!(r.transient_registration_is_empty());assert_eq!(r.call_depth,0);assert_eq!(r.eval_depth,0);}
fn check(s:&str){let mut r=Runtime::for_capacity_test();r.execute(s,&mut NoHost).unwrap();clean(&r);}
#[test]
fn identifier_scan_interrupt_long_word_stops_before_invalid_escape(){
 let source="x".repeat(70_000)+r"\u{G}";let stop=ExecutionInterrupt::new();stop.cancel();
 for (deadline,interrupt,message) in [(None,Some(&stop),"cancelled"),(Some(Instant::now()-Duration::from_secs(1)),None,"deadline")] {
  let mut at=0;let mut next=65_536;let e=identifier_names::read(&source,&mut at,&mut next,deadline,interrupt).err().unwrap();assert!(e.exception.is_none()&&e.message.contains(message),"{}",e.message);assert_eq!(at,65_536);let loc=e.location.unwrap();assert_eq!((loc.line,loc.column),(1,65_537));
 }
 check("var fresh=2;if(fresh!==2)throw 'fresh identifier';");
}
#[test]
fn identifier_scan_interrupt_braced_escape_and_nearby_pending_checkpoint(){
 let source=r"\u{".to_owned()+&"0".repeat(70_000)+"G}";let stop=ExecutionInterrupt::new();stop.cancel();
 for (deadline,interrupt,message) in [(None,Some(&stop),"cancelled"),(Some(Instant::now()-Duration::from_secs(1)),None,"deadline")] {
  let mut at=0;let mut next=65_536;let e=identifier_names::read(&source,&mut at,&mut next,deadline,interrupt).err().unwrap();assert!(e.exception.is_none()&&e.message.contains(message),"{}",e.message);assert_eq!(at,0);let loc=e.location.unwrap();assert_eq!((loc.line,loc.column),(1,65_537));
  let mut at=7;let mut next=8;let e=identifier_names::read(r"paddingabcd\u{G}",&mut at,&mut next,deadline,interrupt).err().unwrap();assert!(e.exception.is_none()&&e.message.contains(message));assert_eq!(at,8);
 }
 let source=r"\u{".to_owned()+&"0".repeat(70_000)+"61}";let mut at=0;let mut next=65_536;let token=identifier_names::read(&source,&mut at,&mut next,None,None).unwrap();assert!(matches!(token,TokenKind::EscapedWord(ref word) if word=="a"));assert_eq!(at,source.len());assert_eq!(next,131_072);
}
#[test]
fn identifier_scan_interrupt_decoding_keys_and_keyword_distinctions(){
 for (source,escaped,expected) in [("word",false,"word"),(r"\u0061",true,"a"),(r"a\u0062",true,"ab"),(r"\u{10400}",true,"𐐀"),(r"\u0069f",true,"if")] {
  let mut at=0;let mut next=65_536;let token=identifier_names::read(source,&mut at,&mut next,None,None).unwrap();assert_eq!(at,source.len());match token{TokenKind::Word(word)=>{assert!(!escaped);assert_eq!(word,expected)},TokenKind::EscapedWord(word)=>{assert!(escaped);assert_eq!(word,expected)},_=>panic!("identifier token")}
 }
 check(r"var \u0061=3,a\u200c=4;var object={\u0069f:7};if(a!==3||a‌!==4||object.if!==7||object['if']!==7)throw 'decoded identifier';");
}
#[test]
fn identifier_scan_interrupt_early_syntax_entry_guards_and_fresh_generation(){
 let mut runtime=Runtime::for_capacity_test();runtime.execute("var effect=0;",&mut NoHost).unwrap();assert!(runtime.execute(r"effect=1;var \u0069f=2;",&mut NoHost).is_err());assert!(matches!(runtime.execute("effect;",&mut NoHost).unwrap(),Value::Number(n) if n==0.0));runtime.execute(r"var \u0062=2;if(b!==2)throw 'fresh escaped identifier';",&mut NoHost).unwrap();clean(&runtime);
 let stop=ExecutionInterrupt::new();stop.cancel();let cap=limits::REGRESSION_CAPACITIES;let mut work=MAX_REGEXP_WORK;let e=tokenize_interruptible("word",&mut work,cap,None,Some(&stop)).err().unwrap();assert!(e.exception.is_none()&&e.message.contains("cancelled"));let mut work=MAX_REGEXP_WORK;let small=limits::Capacities{source_bytes:2,..cap};let e=tokenize_interruptible("word",&mut work,small,None,None).err().unwrap();assert!(e.exception.is_none()&&e.message.contains("source limit"));let fresh=ExecutionInterrupt::new();let mut work=MAX_REGEXP_WORK;tokenize_interruptible(r"\u0061",&mut work,cap,None,Some(&fresh)).unwrap();
}
