//! Passive focus content attributes use native storage, never handler activation.
use super::*;
fn fixture()->(Document,Forms,Page){
 let mut d=crate::html::parse("<!doctype html><html><body><div id=target tabindex=0></div><input id=field value=seed><input id=other value=other></body></html>");d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::new();p.set_location(&crate::navigation::address("https://passive-focus.test/source",&crate::navigation::Location::home()).unwrap());assert_eq!(p.start(&mut d,&mut f,&[]).errors,0,"{}",p.report());(d,f,p)
}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,source:&str){assert_eq!(p.console_eval(d,f,source).errors,0,"{source}\n{}",p.report());}
#[test]
fn passive_focus_attributes_native_storage_keeps_missing_handler_and_live_attr_identity(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var n=document.getElementById('target');n.setAttribute('title','control');if(n.title!=='control')throw 'native positive';
for(var key of ['onfocusin','onfocusout']){if(key in n||key in window)throw 'no advertised handler';var map=n.attributes; n.setAttribute(key,'t');var attr=n.getAttributeNode(key);if(!attr||attr.value!=='t'||attr.ownerElement!==n||map.getNamedItem(key)!==attr)throw 'ordinary native attribute';n.setAttribute(key,'next');if(n.getAttributeNode(key)!==attr||attr.value!=='next')throw 'same native Attr';n.removeAttribute(key);if(attr.ownerElement!==null||attr.value!=='next'||map.getNamedItem(key)!==null)throw 'detached identity';}
"#);
}
#[test]
fn passive_focus_attributes_raw_aliases_observe_exact_old_values_and_same_value_writes(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var n=document.getElementById('target'),watch=new MutationObserver(function(){});watch.observe(n,{attributes:true,attributeOldValue:true});
for(var key of ['onfocusin','onfocusout']){var raw='A\ud800z';n.setAttribute(key,raw);var attr=n.getAttributeNode(key);n.setAttributeNS(null,key,raw);attr.value='B\udfffz';attr.nodeValue='C\ud800z';attr.textContent='D\udfffz';var records=watch.takeRecords();if(records.length!==5||records[0].oldValue!==null||records[1].oldValue!==raw||records[2].oldValue!==raw||records[3].oldValue!=='B\udfffz'||records[4].oldValue!=='C\ud800z'||n.getAttribute(key)!=='D\udfffz'||attr.value!=='D\udfffz')throw 'exact native DOMString and mutation';for(var rec of records)if(rec.target!==n||rec.attributeName!==key||rec.attributeNamespace!==null)throw 'native record';n.removeAttribute(key);records=watch.takeRecords();if(records.length!==1||records[0].oldValue!=='D\udfffz'||attr.value!=='D\udfffz'||attr.ownerElement!==null)throw 'raw detachment';}
"#);
}
#[test]
fn passive_focus_attributes_conversion_toggle_attachment_and_failure_atomicity(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var n=document.getElementById('target'),order='',key={toString:function(){order+='k';return 'ONFOCUSIN';}},value={toString:function(){order+='v';return 'original';}};n.setAttribute(key,value);if(order!=='kv'||n.getAttribute('onfocusin')!=='original')throw 'ordered conversion and HTML fold';var first=n.getAttributeNode('onfocusin');var incoming=document.createAttribute('onfocusin');incoming.value='replacement';if(n.setAttributeNode(incoming)!==first||first.ownerElement!==null||incoming.ownerElement!==n||n.attributes.getNamedItem('onfocusin')!==incoming)throw 'actual attachment replacement';var watch=new MutationObserver(function(){});watch.observe(n,{attributes:true,attributeOldValue:true});var caught=false;try{n.setAttribute('onfocusin',{toString:function(){throw 'sentinel';}});}catch(e){caught=e==='sentinel';}if(!caught||incoming.value!=='replacement'||watch.takeRecords().length)throw 'conversion refusal atomic';if(n.toggleAttribute('onfocusout',false)||!n.toggleAttribute('onfocusout')||n.getAttribute('onfocusout')!==''||!n.toggleAttribute('onfocusout',true)||n.toggleAttribute('onfocusout'))throw 'native toggle';if(n.removeAttribute('absent')!==undefined)throw 'missing removal';
"#);
}
#[test]
fn passive_focus_attributes_clone_and_import_preserve_raw_data_without_handler_semantics(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var n=document.getElementById('target');for(var key of ['onfocusin','onfocusout'])n.setAttribute(key,'R\ud800'+key);var copy=n.cloneNode(false);if(copy===n||copy.parentNode!==null||copy.ownerDocument!==document)throw 'independent clone';for(var key of ['onfocusin','onfocusout'])if(copy.getAttribute(key)!==n.getAttribute(key)||copy.getAttributeNode(key)===n.getAttributeNode(key))throw 'raw clone data';var owner=document.implementation.createHTMLDocument('owner'),source=owner.createElement('div');source.setAttribute('onfocusin','A\udfffz');source.setAttribute('onfocusout','B\ud800z');var imported=document.importNode(source,false);if(imported.ownerDocument!==document||imported.parentNode!==null||imported.getAttribute('onfocusin')!=='A\udfffz'||imported.getAttribute('onfocusout')!=='B\ud800z'||source.ownerDocument!==owner)throw 'raw passive materialization';
"#);
}
#[test]
fn passive_focus_attributes_never_compile_or_run_on_native_or_synthetic_focus(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var n=document.getElementById('field'),other=document.getElementById('other'),executed=0,listened=0;for(var key of ['onfocusin','onfocusout'])n.setAttribute(key,'executed++;');n.addEventListener('focusin',function(e){if(!(e instanceof FocusEvent)||e.target!==n)throw 'native focus event';listened++;});
"#);
 let a=(0..d.nodes.len()).find(|&i|d.attr(i,"id")==Some("field")).unwrap();let b=(0..d.nodes.len()).find(|&i|d.attr(i,"id")==Some("other")).unwrap();
 p.begin_job();assert_eq!(p.focus_transition(&mut d,&mut f,None,Some(a)).errors,0,"{}",p.report());p.begin_job();assert_eq!(p.focus_transition(&mut d,&mut f,Some(a),Some(b)).errors,0,"{}",p.report());
 run(&mut d,&mut f,&mut p,r#"n.dispatchEvent(new FocusEvent('focusin',{bubbles:true}));n.dispatchEvent(new FocusEvent('focusout',{bubbles:true}));if(executed!==0||listened!==2||document.activeElement!==other)throw 'passive metadata must not compile or change focus';if('onfocusin' in n||'onfocusout' in n)throw 'no handler exposure';"#);
}
#[test]
fn passive_focus_attributes_keep_supported_handler_namespace_and_foreign_guards(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var n=document.getElementById('target'),owner=document.implementation.createHTMLDocument('owner'),active=owner.createElement('div'),foreign=owner.createElement('div');active.setAttribute('onclick','throw 1');foreign.setAttributeNS('urn:foreign','onfocusin','foreign');
"#);
 for (code,message) in [("document.importNode(foreign,false);","limit")]{
  let before=format!("{:?}",d.nodes);p.begin_job();p.state.copy_work=0;let error=p.runtime.execute(code,&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains(message),"{code}: {error}");assert_eq!(format!("{:?}",d.nodes),before);
 }
 p.begin_job();run(&mut d,&mut f,&mut p,r#"n.setAttribute('onclick','throw 2');if(typeof n.onclick!=='function'||typeof document.importNode(active,false).onclick!=='function')throw 'handlers';if(foreign.getAttributeNS('urn:foreign','onfocusin')!=='foreign'||document.importNode(foreign,false).getAttributeNS('urn:foreign','onfocusin')!=='foreign')throw 'preserved refusal';var alias=document.createElement('div');alias.setAttributeNS('urn:foreign','onfocusin','first');alias.setAttribute('onfocusin','second');if(alias.hasAttributeNS(null,'onfocusin')||alias.getAttributeNS('urn:foreign','onfocusin')!=='second')throw 'qualified setter matches existing attribute';n.setAttributeNS('urn:foreign','p:onfocusin','separate');n.setAttribute('onfocusin','native');n.removeAttributeNS(null,'onfocusin');if(n.getAttributeNS('urn:foreign','onfocusin')!=='separate'||n.hasAttributeNS(null,'onfocusin'))throw 'exact namespace separation';"#);
}
