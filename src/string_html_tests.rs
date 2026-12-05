//! Original browser legacy String CreateHTML witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self, _:u32, _:&str)->Result<Value,String>{panic!("unexpected native read")}
 fn set(&mut self, _:u32, _:&str, _:Value)->Result<(),String>{panic!("unexpected native write")}
 fn call(&mut self, _:u32, _:&str, _:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
fn check(s:&str){let mut r=Runtime::for_test();r.execute(s,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());}
const CASES: &[(&str,&str,&str,bool)] = &[
 ("anchor","<a name=\"","</a>",true),("big","<big>","</big>",false),
 ("blink","<blink>","</blink>",false),("bold","<b>","</b>",false),
 ("fixed","<tt>","</tt>",false),("fontcolor","<font color=\"","</font>",true),
 ("fontsize","<font size=\"","</font>",true),("italics","<i>","</i>",false),
 ("link","<a href=\"","</a>",true),("small","<small>","</small>",false),
 ("strike","<strike>","</strike>",false),("sub","<sub>","</sub>",false),
 ("sup","<sup>","</sup>",false),
];
#[test]
fn string_html_wrappers_all_thirteen_tags_missing_extra_and_primitive_arguments(){
 check(r#"var expected=['<a name="undefined">x</a>','<big>x</big>','<blink>x</blink>','<b>x</b>','<tt>x</tt>','<font color="undefined">x</font>','<font size="undefined">x</font>','<i>x</i>','<a href="undefined">x</a>','<small>x</small>','<strike>x</strike>','<sub>x</sub>','<sup>x</sup>'],names=['anchor','big','blink','bold','fixed','fontcolor','fontsize','italics','link','small','strike','sub','sup'];for(var i=0;i<names.length;i++){if('x'[names[i]]()!==expected[i])throw names[i];}if('x'.anchor(null,Symbol())!=='<a name="null">x</a>'||'x'.fontsize(12)!=='<font size="12">x</font>'||'x'.fontcolor(false)!=='<font color="false">x</font>'||'x'.link(BigInt(12))!=='<a href="12">x</a>')throw 'primitive attributes';var unused={toString:function(){throw 'unused';}};for(var name of ['big','blink','bold','fixed','italics','small','strike','sub','sup']){if('x'[name](unused,Symbol()).indexOf('x')<0)throw 'ignored';}if(String.prototype.bold.call(12)!=='<b>12</b>'||String.prototype.bold.call(true)!=='<b>true</b>'||String.prototype.bold.call(new String('x'))!=='<b>x</b>')throw 'generic';"#);
}
#[test]
fn string_html_wrappers_every_quote_only_attribute_escaping_and_raw_receiver(){
 check(r#"var s='<&"\ud800',v='"a"&<>\'\udfff"';if(s.link(v)!=='<a href="&quot;a&quot;&<>\'\udfff&quot;">'+s+'</a>')throw 'every quote only';if(s.bold()!=='<b>'+s+'</b>'||'x'.anchor('&quot;')!=='<a name="&quot;">x</a>'||''.link('')!=='<a href=""></a>')throw 'unchanged';if('x'.fontcolor('not a color')!=='<font color="not a color">x</font>'||'x'.link('javascript:example')!=='<a href="javascript:example">x</a>')throw 'string result only';"#);
 let mut r=Runtime::for_test();let value=r.string_html_value(&Value::StringUnits(vec![0xd83d,0xde00]),"big",&[],&mut NoHost).unwrap();assert!(matches!(value,Value::String(ref s) if s=="<big>😀</big>"));
}
#[test]
fn string_html_wrappers_all_literal_surrogates_preserved_in_receiver_and_attribute(){
 let mut r=Runtime::for_test();let bytes=r.value_bytes;
 for unit in 0xd800..=0xdfff {for &(name,head,tail,attribute) in CASES {r.begin_job();let source=Value::StringUnits(vec![unit]);let args=[Value::StringUnits(vec![unit])];let value=r.string_html_value(&source,name,&args,&mut NoHost).unwrap();let mut expected:Vec<u16>=head.encode_utf16().collect();if attribute{expected.push(unit);expected.extend("\">".encode_utf16());}expected.push(unit);expected.extend(tail.encode_utf16());assert!(matches!(value,Value::StringUnits(ref s) if s==&expected),"{name} {unit:#06x}");assert_eq!(r.value_bytes,bytes);assert!(r.transient_registration_is_empty());}}
}
#[test]
fn string_html_wrappers_receiver_attribute_once_order_reentry_and_abrupt_identity(){
 check(r#"var log='',source='A\ud800',receiver={[Symbol.toPrimitive]:function(h){if(h!=='string')throw 'receiver hint';log+='R';return source;}},attribute={[Symbol.toPrimitive]:function(h){if(h!=='string'||'inner'.bold()!=='<b>inner</b>')throw 'attribute hint';log+='V';source='changed';return '"\udfff';}};if(String.prototype.anchor.call(receiver,attribute)!=='<a name="&quot;\udfff">A\ud800</a>'||log!=='RV')throw 'once captured';var marker={},calls=0,late={toString:function(){calls++;return 'late';}},caught;try{String.prototype.link.call({toString:function(){throw marker;}},late);}catch(e){caught=e;}if(caught!==marker||calls)throw 'receiver abrupt';for(var bad of [null,undefined,Symbol()]){caught=undefined;try{String.prototype.anchor.call(bad,late);}catch(e){caught=e;}if(!(caught instanceof TypeError)||calls)throw 'receiver guard';}caught=undefined;try{'ok'.link({toString:function(){throw marker;}});}catch(e){caught=e;}if(caught!==marker)throw 'attribute abrupt';for(var method of ['anchor','link','fontcolor','fontsize']){caught=undefined;try{'x'[method](Symbol());}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'attribute symbol';}"#);
 let mut r=Runtime::for_test();for (receiver,args) in [(Value::Host(42),vec![]),(Value::String("x".into()),vec![Value::Host(42)])]{r.begin_job();let fault=r.prototype_builtin(Builtin::StringMethod("anchor"),&args,receiver,&mut NoHost).unwrap_err();assert!(fault.message.contains("No conversion permission or hook read was granted"),"{}",fault.message);assert!(fault.exception.is_none());assert!(r.transient_registration_is_empty());}
}
#[test]
fn string_html_wrappers_size_workspace_copy_steps_midoutput_refund_and_recovery(){
 let mut r=Runtime::for_test();let bytes=r.value_bytes;let heap=r.limits.heap;let cap=r.limits.capacity.string_bytes;let source=Value::StringUnits(vec![0xd800;128]);
 for mode in ["size","workspace","copy","scan","midoutput"] {r.limits.heap=heap;r.limits.capacity.string_bytes=cap;r.begin_job();match mode{"size"=>r.limits.capacity.string_bytes=269,"workspace"=>r.limits.heap.retained_values=bytes+256,"copy"=>r.copy_bytes=0,"scan"=>r.steps=0,_=>r.steps=145};let fault=r.string_html_value(&source,"bold",&[],&mut NoHost).expect_err(mode);assert!(fault.exception.is_none(),"{mode}");assert_eq!(r.value_bytes,bytes,"{mode}: {}",fault.message);assert!(r.transient_registration_is_empty());}
 r.limits.heap=heap;r.limits.capacity.string_bytes=cap;r.begin_job();let result=r.string_html_value(&source,"bold",&[],&mut NoHost).unwrap();assert!(matches!(result,Value::StringUnits(ref u) if u.len()==135));assert_eq!(r.value_bytes,bytes);
}
#[test]
fn string_html_wrappers_callback_publication_refund_matches_standalone_conversion(){
 let setup="var published,source='x'.repeat(4096),attribute={toString:function(){published={kept:7};return 'quote';}};";let mut r=Runtime::for_test();r.execute(setup,&mut NoHost).unwrap();let source=r.binding_value(r.global_environment,"source").unwrap();let attribute=r.binding_value(r.global_environment,"attribute").unwrap();let bytes=r.value_bytes;let heap=r.limits.heap;r.limits.heap.retained_values=bytes+8192;r.begin_job();let fault=r.string_html_value(&source,"link",&[attribute],&mut NoHost).unwrap_err();assert!(fault.message.contains("workspace limit"),"{}",fault.message);let actual=r.value_bytes;assert!(r.transient_registration_is_empty());r.limits.heap=heap;r.begin_job();r.execute("if(published.kept!==7||'x'.bold()!=='<b>x</b>')throw 'publication';",&mut NoHost).unwrap();
 let mut control=Runtime::for_test();control.execute(setup,&mut NoHost).unwrap();let source=control.binding_value(control.global_environment,"source").unwrap();let attribute=control.binding_value(control.global_environment,"attribute").unwrap();let bytes=control.value_bytes;control.limits.heap.retained_values=bytes+8192-source.bytes();control.begin_job();let attribute=control.copy_value(&attribute).unwrap();assert_eq!(control.primitive_with_hint(attribute,true,&mut NoHost).unwrap().to_text(),"quote");assert_eq!(actual,control.value_bytes);assert!(control.transient_registration_is_empty());
}
#[test]
fn string_html_wrappers_fatal_conversion_fresh_job_and_microtask_boundaries(){
 let mut r=Runtime::for_test();r.execute("var published,attribute={toString:function(){published={kept:9};while(true){}}};",&mut NoHost).unwrap();let limit=r.limits.steps;r.limits.steps=2048;r.begin_job();let fault=r.execute("'x'.link(attribute);",&mut NoHost).unwrap_err();assert!(fault.contains("2048"),"{fault}");assert!(r.transient_registration_is_empty());r.limits.steps=limit;r.begin_job();r.execute("if(published.kept!==9)throw 'publication';var output,tail=0;Promise.resolve().then(function(){output='x\\ud800'.bold();});Promise.resolve().then(function(){tail++;});",&mut NoHost).unwrap();assert!(r.microtask_checkpoint(&mut NoHost).unwrap().is_empty());r.begin_job();r.execute("if(output!=='<b>x\\ud800</b>'||tail!==1)throw 'queue';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
#[test]
fn string_html_wrappers_intrinsic_realm_metadata_and_caller_restore(){
 let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();for name in ["String","TypeError"]{let value=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,name)).unwrap();r.define_global(&format!("Child{name}"),value).unwrap();}
 r.execute(r#"for(var name of ['anchor','big','blink','bold','fixed','fontcolor','fontsize','italics','link','small','strike','sub','sup']){var f=ChildString.prototype[name],d=Object.getOwnPropertyDescriptor(ChildString.prototype,name),arity=['anchor','fontcolor','fontsize','link'].includes(name)?1:0;if(f.name!==name||f.length!==arity||Object.hasOwn(f,'prototype')||d.enumerable||!d.writable||!d.configurable||Object.getPrototypeOf(f)!==ChildString.prototype.bold.__proto__)throw 'metadata';for(var bad of [null,undefined,Symbol()]){var caught;try{f.call(bad);}catch(e){caught=e;}if(!(caught instanceof ChildTypeError)||Object.getPrototypeOf([])!==Array.prototype)throw 'realm';}}if(ChildString.prototype.bold.call('x\ud800')!=='<b>x\ud800</b>')throw 'result';var caught;try{new ChildString.prototype.bold();}catch(e){caught=e;}if(!(caught instanceof ChildTypeError))throw 'not constructor';"#,&mut NoHost).unwrap();assert_eq!(r.active_realm,None);assert_eq!(r.global_environment,0);assert!(r.transient_registration_is_empty());
}
