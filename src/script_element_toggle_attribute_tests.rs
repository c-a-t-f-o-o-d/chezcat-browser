//! Original Element.toggleAttribute witnesses over real native attribute lists.
use super::*;
fn fixture()->(Document,Forms,Page){let mut d=crate::html::parse("<!doctype html><html><body></body></html>");d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::new();p.set_location(&crate::navigation::address("https://toggle-attr.test/source",&crate::navigation::Location::home()).unwrap());assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,s:&str){assert_eq!(p.console_eval(d,f,s).errors,0,"{s}\n{}",p.report());}
#[test]
fn element_toggle_attribute_metadata_brand_validation_force_presence_and_noops(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var method=Element.prototype.toggleAttribute,desc=Object.getOwnPropertyDescriptor(Element.prototype,'toggleAttribute'),node=document.createElement('span'),calls=0,poison={toString:function(){calls++;throw 'converted';}};
if(node.toggleAttribute!==method||method.name!=='toggleAttribute'||method.length!==1||!desc.writable||!desc.enumerable||!desc.configurable||Object.hasOwn(node,'toggleAttribute'))throw 'native metadata';
for(var fake of [null,undefined,{},Object.create(Element.prototype),document]){var caught;try{method.call(fake,poison);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'genuine Element brand';}
var caught;try{method.call(node);}catch(e){caught=e;}if(!(caught instanceof TypeError)||calls)throw 'required arity before conversion';
for(var bad of ['', 'a b','a=b','a/b','a>b',String.fromCharCode(0)]){var caught;try{method.call(node,bad,false);}catch(e){caught=e;}if(!(caught instanceof DOMException)||caught.name!=='InvalidCharacterError')throw 'validate name even forced noop';}
var watch=new MutationObserver(function(){});watch.observe(node,{attributes:true,attributeOldValue:true});
if(node.toggleAttribute('data-flag',false)!==false||watch.takeRecords().length||node.hasAttribute('data-flag'))throw 'absent forced noop';
if(node.toggleAttribute('DATA-FLAG')!==true||node.getAttribute('data-flag')!=='')throw 'empty attribute and HTML folding';var a=node.getAttributeNode('data-flag');watch.takeRecords();
a.value='kept';watch.takeRecords();var force={toString:function(){throw 'force stringify';},valueOf:function(){throw 'force primitive';}};
if(node.toggleAttribute('data-flag',force)!==true||node.toggleAttribute('data-flag',Symbol('truthy'))!==true||node.getAttributeNode('data-flag')!==a||a.value!=='kept'||watch.takeRecords().length)throw 'present forced noops preserve Attr and value';
if(node.toggleAttribute('data-flag',undefined)!==false||a.ownerElement!==null||a.value!=='kept')throw 'explicit undefined removes';var records=watch.takeRecords();if(records.length!==1||records[0].oldValue!=='kept'||records[0].target!==node)throw 'single actual removal';
if(node.toggleAttribute('data-flag')!==true||node.toggleAttribute('data-flag')!==false)throw 'omitted force alternates';
"#);
}
#[test]
fn element_toggle_attribute_inert_xml_foreign_namespaces_raw_names_and_observers(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var html=document.implementation.createHTMLDocument('owner'),xml=document.implementation.createDocument('urn:element','e:Root');
for(var node of [html.createElement('span'),xml.documentElement,xml.createElementNS('http://www.w3.org/1999/xhtml','div'),html.createElementNS('http://www.w3.org/2000/svg','svg')]){
 var fold=node.ownerDocument===html&&node.namespaceURI==='http://www.w3.org/1999/xhtml',name=fold?'data-case':'data-Case',watch=new MutationObserver(function(){});watch.observe(node,{attributes:true,attributeOldValue:true});
 if(node.toggleAttribute('data-Case')!==true||node.getAttributeNode(name)===null)throw 'actual owner namespace case';var a=node.getAttributeNode(name);a.value='raw\ud800';watch.takeRecords();
 if(node.toggleAttribute('data-Case',true)!==true||node.getAttributeNode(name)!==a||a.value.charCodeAt(3)!==0xd800||watch.takeRecords().length)throw 'inert noop keeps raw identity';
 if(node.toggleAttribute('data-Case',false)!==false||a.ownerElement!==null||a.ownerDocument!==node.ownerDocument||a.value.charCodeAt(3)!==0xd800)throw 'actual inert detach';var rows=watch.takeRecords();if(rows.length!==1||rows[0].oldValue.charCodeAt(3)!==0xd800||rows[0].attributeName!==name)throw 'actual namespace observation';
}
var node=html.createElement('span'),raw='data-\ud800';if(!node.toggleAttribute(raw)||node.getAttributeNames()[0]!==raw||node.toggleAttribute(raw))throw 'exact raw DOMString name';
var foreign=xml.documentElement,a=xml.createAttributeNS('urn:attribute','p:Case');a.value='kept';foreign.attributes.setNamedItem(a);if(foreign.toggleAttribute('p:Case',false)!==false||a.ownerElement!==null||a.namespaceURI!=='urn:attribute')throw 'qualified lookup removes actual namespaced Attr';
"#);
}
#[test]
fn element_toggle_attribute_conversion_reentry_and_abrupt_completion_use_current_list(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var node=document.createElement('span'),calls=0,key={toString:function(){calls++;node.setAttribute('data-note','during');return 'data-note';}};
if(node.toggleAttribute(key)!==false||calls!==1||node.hasAttribute('data-note'))throw 'lookup follows conversion reentry';
var marker={},bad={toString:function(){node.setAttribute('data-note','committed');throw marker;}},caught;try{node.toggleAttribute(bad);}catch(e){caught=e;}if(caught!==marker||node.getAttribute('data-note')!=='committed')throw 'prior author effect survives abrupt conversion';
var method=Element.prototype.toggleAttribute;node.toggleAttribute=function(){return 'own';};if(node.toggleAttribute()!=='own')throw 'own method shadow';delete node.toggleAttribute;if(node.toggleAttribute!==method)throw 'canonical prototype identity';Element.prototype.toggleAttribute=function(){return 'author';};if(node.toggleAttribute()!=='author'||method.call(node,'data-note')!==false)throw 'saved native method';delete Element.prototype.toggleAttribute;if(node.toggleAttribute!==undefined)throw 'deleted prototype method restored native fallback';
"#);
}
#[test]
fn element_toggle_attribute_copy_work_deadline_refusal_is_atomic_and_recovers(){
 for mode in 0..3{let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var node=document.createElement('span'),watch=new MutationObserver(function(){});watch.observe(node,{attributes:true});");p.begin_job();let before=(format!("{:?}",d.nodes),p.state.attributes.len(),p.state.dom_commits);if mode==0{p.state.copy_work=0;}else if mode==1{p.state.host_work=0;}else{p.state.execution_deadline=Some(Instant::now());}
 let error=p.runtime.execute("node.toggleAttribute('data-note');",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains(if mode==0{"DOM string work"}else if mode==1{"DOM work"}else{"computation time"}),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.attributes.len(),p.state.dom_commits),before);p.state.execution_deadline=None;
 run(&mut d,&mut f,&mut p,"if(node.hasAttribute('data-note')||watch.takeRecords().length)throw 'failed add published';if(node.toggleAttribute('data-note')!==true||node.getAttribute('data-note')!==''||watch.takeRecords().length!==1)throw 'native toggle recovery';");}
}
#[test]
fn element_toggle_attribute_child_script_origin_denial_precedes_name_conversion(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var node=document.createElement('span'),frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var w=frame.contentWindow,call=w.Function('f','n','k','return f.call(n,k);'),saved=Element.prototype.toggleAttribute,calls=0,key={toString:function(){calls++;return 'data-note';}};
if(call(saved,node,key)!==true||calls!==1)throw 'same origin toggle';calls=0;
"#);p.set_location(&crate::navigation::address("https://other-toggle.test/",&crate::navigation::Location::home()).unwrap());let before=(format!("{:?}",d.nodes),p.state.attributes.len(),p.state.dom_commits);assert_eq!(p.console_eval(&mut d,&mut f,"call(saved,node,key);").errors,1);assert!(p.report().contains("origin"),"{}",p.report());assert_eq!((format!("{:?}",d.nodes),p.state.attributes.len(),p.state.dom_commits),before);run(&mut d,&mut f,&mut p,"if(calls||!node.hasAttribute('data-note')||saved.call(node,'data-note')!==false)throw 'native origin recovery';");
}

#[test]
fn element_toggle_attribute_form_named_control_precedence_and_saved_native_method(){
 let mut d=crate::html::parse("<!doctype html><html><body><form id=f><input id=shadow name=toggleAttribute></form></body></html>");d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::new();assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);run(&mut d,&mut f,&mut p,r#"var form=document.getElementById('f'),shadow=document.getElementById('shadow'),saved=Element.prototype.toggleAttribute;if(form.toggleAttribute!==shadow)throw 'form named control shadows inherited method';if(saved.call(form,'data-flag')!==true||!form.hasAttribute('data-flag')||form.toggleAttribute!==shadow||saved.call(form,'data-flag')!==false)throw 'saved native form toggle';shadow.name='other';var desc=Object.getOwnPropertyDescriptor(Element.prototype,'toggleAttribute');Element.prototype.toggleAttribute=function(){return 'form author';};if(form.toggleAttribute()!=='form author'||saved.call(form,'data-flag')!==true)throw 'form prototype override';delete Element.prototype.toggleAttribute;if(form.toggleAttribute!==undefined)throw 'form deleted prototype restored';Object.defineProperty(Element.prototype,'toggleAttribute',desc);if(form.toggleAttribute!==saved)throw 'form prototype restoration';"#);
}
