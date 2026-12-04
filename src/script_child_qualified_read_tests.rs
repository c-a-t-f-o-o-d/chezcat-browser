//! Initial child qualified-name reads use the actual native owner and list.
use super::*;
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,s:&str){assert_eq!(p.console_eval(d,f,s).errors,0,"{s}\n{}",p.report());}
fn fixture()->(Document,Forms,Page){
 let mut d=crate::html::parse("<!doctype html><html><body><p id=target></p></body></html>");d.scripting_enabled=true;
 let mut f=Forms::new(&d);let mut p=Page::new();p.set_location(&crate::navigation::address("https://child-qualified.test/",&crate::navigation::Location::home()).unwrap());assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);
 run(&mut d,&mut f,&mut p,"var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var w=frame.contentWindow,child=w.document,body=child.body,has=Element.prototype.hasAttribute,get=Element.prototype.getAttribute,childHas=w.Element.prototype.hasAttribute,childGet=w.Element.prototype.getAttribute;");(d,f,p)
}
fn attributes(p:&mut Page)->&mut Vec<crate::html::Attribute>{let NodeKind::Element{attrs,..}=&mut p.state.blank_frames[0].document.nodes[3].kind else{panic!("child body")};attrs}
fn add(p:&mut Page,qualified:DomString,value:DomString,uri:Option<&str>){attributes(p).push(crate::html::Attribute{name:crate::html::AttributeName{qualified,namespace:uri.map(|uri|vec![crate::html::AttributeNamespace{uri:uri.into(),prefix:Some("p".into()),local:"local".into()}]).unwrap_or_default()},value});}

#[test]
fn child_qualified_reads_canonical_metadata_brands_binding_and_abrupt_identity(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
for(var entry of [['hasAttribute',childHas,false],['getAttribute',childGet,null]]){
 var name=entry[0],method=entry[1],desc=Object.getOwnPropertyDescriptor(w.Element.prototype,name);
 if(body[name]!==method||Object.hasOwn(body,name)||method.name!==name||method.length!==1||desc.value!==method||!desc.writable||!desc.enumerable||!desc.configurable)throw 'canonical metadata';
 var calls=0,arg={toString:function(){calls++;return 'missing';}};
 for(var receiver of [child,{},null,Object.create(w.Element.prototype)]){var error;try{method.call(receiver,arg);}catch(e){error=e;}if(!(error instanceof w.TypeError)||calls)throw 'brand before conversion';}
 var error;try{method.call(body);}catch(e){error=e;}if(!(error instanceof w.TypeError)||calls)throw 'arity before conversion';
 if(method.call(body,arg,{toString:function(){throw 'extra';}})!==entry[2]||calls!==1)throw 'once and ignored extra';
 var thrown={},seen=false;try{method.call(body,{toString:function(){throw thrown;}});}catch(e){seen=e===thrown;}if(!seen)throw 'abrupt identity';
 var error;try{method.call(body,Symbol());}catch(e){error=e;}if(!(error instanceof w.TypeError))throw 'symbol refusal';
 w.Element.prototype[name]=function(){return 'author';};if(body[name]()!=='author'||method.call(body,'missing')!==entry[2])throw 'saved operation';w.Element.prototype[name]=method;
}
"#);
}

#[test]
fn child_qualified_reads_current_order_query_only_ascii_fold_raw_units_and_owner_kind(){
 let(mut d,mut f,mut p)=fixture();
 add(&mut p,"data-x".into(),String::new().into(),None);add(&mut p,"p:local".into(),"first".into(),Some("urn:a"));add(&mut p,"p:local".into(),"second".into(),Some("urn:b"));add(&mut p,"UPPER".into(),"upper".into(),None);
 add(&mut p,DomString::from_units(&[0x78,0xd800],usize::MAX).unwrap(),DomString::from_units(&[0xdfff,0x76],usize::MAX).unwrap(),None);add(&mut p,"Ä".into(),"nonascii".into(),None);
 run(&mut d,&mut f,&mut p,r#"
for(var m of [has,childHas]){if(!m.call(body,'DATA-X')||!m.call(body,'P:LOCAL')||m.call(body,'local')||m.call(body,'UPPER')||m.call(body,'upper')||m.call(body,'ä')||!m.call(body,'Ä'))throw 'qualified query only ASCII fold';}
for(var m of [get,childGet]){if(m.call(body,'DATA-X')!==''||m.call(body,'missing')!==null||m.call(body,'P:LOCAL')!=='first')throw 'first qualified match and missing';}
if(body.getAttribute('X\ud800')!=='\udfffv'||!body.hasAttribute('X\ud800')||body.hasAttribute('x\ufffd'))throw 'exact raw units';
"#);
 attributes(&mut p).remove(1);run(&mut d,&mut f,&mut p,"if(body.getAttribute('p:local')!=='second')throw 'live first match';");
 p.state.blank_frames[0].document.kind=crate::html::DocumentKind::Xml;
 run(&mut d,&mut f,&mut p,"if(get.call(body,'UPPER')!=='upper'||has.call(body,'upper')||get.call(body,'DATA-X')!==null)throw 'XML owner is case exact';");
 p.state.blank_frames[0].document.kind=crate::html::DocumentKind::Html;p.state.blank_frames[0].document.nodes[3].namespace=crate::html::Namespace::Svg;
 run(&mut d,&mut f,&mut p,"if(get.call(body,'UPPER')!=='upper'||has.call(body,'upper')||get.call(body,'DATA-X')!==null)throw 'foreign namespace is case exact';");
 attributes(&mut p).clear();run(&mut d,&mut f,&mut p,"if(has.call(body,'data-x')||get.call(body,'data-x')!==null)throw 'native current absence';");
}

#[test]
fn child_qualified_reads_origin_refusal_precedes_conversion_and_caller_recovers(){
 let(mut d,mut f,mut p)=fixture();add(&mut p,"native".into(),"child".into(),None);
 run(&mut d,&mut f,&mut p,"var own=w.Function('return document.body.getAttribute(\"native\");'),foreign=w.Function('node','return Element.prototype.hasAttribute.call(node,\"id\");'),target=document.getElementById('target');if(own()!=='child'||foreign(target)!==true)throw 'same origin setup';var calls=0,poison={toString:function(){calls++;return 'native';}};");
 p.set_location(&crate::navigation::address("https://other-qualified.test/",&crate::navigation::Location::home()).unwrap());
 for source in ["has.call(body,poison);","get.call(body,poison);","childHas.call(body,poison);","childGet.call(body,poison);","foreign(target);"]{
  let before=(p.state.retained,p.state.dom_commits,p.state.attributes.len());assert_eq!(p.console_eval(&mut d,&mut f,source).errors,1);assert!(p.report().contains("same-origin"),"{}",p.report());assert_eq!((p.state.retained,p.state.dom_commits,p.state.attributes.len()),before);
  run(&mut d,&mut f,&mut p,"if(calls||own()!=='child'||has.call(target,'id')!==true)throw 'caller recovery';");
 }
}

#[test]
fn child_qualified_reads_resource_refusals_do_not_mutate_and_presence_needs_no_copy(){
 let(mut d,mut f,mut p)=fixture();add(&mut p,"native".into(),"child value".into(),None);
 let Value::Host(body)=p.runtime.execute("body",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap()else{panic!("child body")};let args=[Value::String("NATIVE".into())];
 let before=format!("{:?}",p.state.blank_frames[0].document.nodes);let state=(p.state.retained,p.state.dom_commits,p.state.attributes.len());let bound=p.state.limits.host.string_bytes;
 for refusal in 0..4{
  p.begin_job();match refusal{0=>p.state.host_work=0,1=>p.state.copy_work=0,2=>p.state.execution_deadline=Some(Instant::now()),_=>p.state.limits.host.string_bytes=1};
  assert!(Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}.child_qualified_attribute_read(body,&args,false).is_err());assert_eq!(format!("{:?}",p.state.blank_frames[0].document.nodes),before);assert_eq!((p.state.retained,p.state.dom_commits,p.state.attributes.len()),state);
  p.state.execution_deadline=None;p.state.limits.host.string_bytes=bound;p.begin_job();assert!(matches!(Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}.child_qualified_attribute_read(body,&args,false).unwrap(),Value::String(ref s) if s=="child value"));
 }
 p.begin_job();p.state.copy_work=0;p.state.retained_limit=p.state.retained;assert!(matches!(Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}.child_qualified_attribute_read(body,&args,true).unwrap(),Value::Bool(true)));
}
