//! Native NamedNodeMap removal retains actual Attr identity and checked effects.
use super::*;
fn fixture()->(Document,Forms,Page){let mut doc=crate::html::parse("<!doctype html><html><body></body></html>");doc.scripting_enabled=true;let mut forms=Forms::new(&doc);let mut page=Page::new();page.set_location(&crate::navigation::address("https://map-remove.test/source",&crate::navigation::Location::home()).unwrap());assert_eq!(page.start(&mut doc,&mut forms,&[]).errors,0);(doc,forms,page)}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,s:&str){assert_eq!(p.console_eval(d,f,s).errors,0,"{s}\n{}",p.report());}
#[test]
fn named_map_removers_metadata_brands_missing_arity_and_native_not_found(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var node=document.createElement('span'),map=node.attributes,P=NamedNodeMap.prototype,calls=0,poison={toString:function(){calls++;throw 'converted';}};
for(var name of ['removeNamedItem','removeNamedItemNS']){
 var method=P[name],desc=Object.getOwnPropertyDescriptor(P,name),ns=name==='removeNamedItemNS';
 if(method.name!==name||method.length!==(ns?2:1)||!desc.writable||!desc.enumerable||!desc.configurable||Object.hasOwn(map,name))throw 'canonical metadata';
 for(var fake of [null,undefined,{},Object.create(P),node]){var caught;try{method.call(fake,poison,poison);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'genuine map brand';}
 var caught;try{method.call(map);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'required arity';
 var caught;try{method.apply(map,ns?[null,'absent'] : ['absent']);}catch(e){caught=e;}if(!(caught instanceof DOMException)||caught.name!=='NotFoundError'||caught.code!==8||map.length)throw 'native missing Attr exception';
}
if(calls)throw 'invalid receiver converted author arguments';
"#);
}
#[test]
fn named_map_removers_main_and_inert_live_order_identity_raw_values_and_observers(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
for(var owner of [document,document.implementation.createHTMLDocument('inert')]){
 var node=owner.createElement('span'),map=node.attributes,first=owner.createAttribute('data-first'),a=owner.createAttribute('data-note'),last=owner.createAttribute('data-last');a.value='raw\ud800';map.setNamedItem(first);map.setNamedItem(a);map.setNamedItem(last);
 var watch=new MutationObserver(function(){});watch.observe(node,{attributes:true,attributeOldValue:true});
 if(map.removeNamedItem('DATA-NOTE')!==a||map!==node.attributes||map.length!==2||map[0]!==first||map[1]!==last||a.ownerElement!==null||a.ownerDocument!==owner||a.value.charCodeAt(3)!==0xd800||node.hasAttribute('data-note'))throw 'native removal identity and live order';
 var records=watch.takeRecords();if(records.length!==1||records[0].target!==node||records[0].attributeName!=='data-note'||records[0].oldValue.charCodeAt(3)!==0xd800)throw 'actual old value record';
 var caught;try{map.removeNamedItem('data-note');}catch(e){caught=e;}if(!(caught instanceof DOMException)||caught.name!=='NotFoundError'||watch.takeRecords().length)throw 'missing has no removal';
 if(map.setNamedItem(a)!==null||map[2]!==a)throw 'reattachment uses same Attr';watch.takeRecords();if(map.removeNamedItemNS('', 'data-note')!==a||map.length!==2||watch.takeRecords().length!==1)throw 'empty namespace normalization';
}
"#);
}
#[test]
fn named_map_removers_namespaces_xml_case_conversion_reentry_and_abrupt_completion(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createDocument('urn:element','e:Root'),node=owner.documentElement,map=node.attributes,uri='urn:raw\ud800',a=owner.createAttributeNS(uri,'p:Case');a.value='kept';map.setNamedItem(a);
var caught;try{map.removeNamedItemNS(uri,'case');}catch(e){caught=e;}if(!(caught instanceof DOMException)||caught.name!=='NotFoundError'||a.ownerElement!==node)throw 'XML local name is exact';
if(map.removeNamedItemNS(uri,'Case')!==a||a.namespaceURI!==uri||a.name!=='p:Case'||a.value!=='kept'||a.ownerElement!==null)throw 'raw namespace and removed identity';
var old=owner.createAttribute('MiXeD'),replacement=owner.createAttribute('MiXeD');old.value='old';replacement.value='new';map.setNamedItem(old);var calls=0,key={toString:function(){calls++;map.setNamedItem(replacement);return 'MiXeD';}};
if(map.removeNamedItem(key)!==replacement||old.ownerElement!==null||replacement.ownerElement!==null||calls!==1||map.length)throw 'lookup follows author conversion reentry';
map.setNamedItem(old);var marker={},bad={toString:function(){throw marker;}},caught;try{map.removeNamedItem(bad);}catch(e){caught=e;}if(caught!==marker||old.ownerElement!==node||map[0]!==old)throw 'abrupt conversion does not remove';
var caught;try{map.removeNamedItem('mixed');}catch(e){caught=e;}if(!(caught instanceof DOMException)||caught.name!=='NotFoundError'||old.ownerElement!==node)throw 'XML qualified name exact';
if(map.removeNamedItemNS(undefined,'MiXeD')!==old)throw 'nullable undefined namespace';
"#);
}
#[test]
fn named_map_removers_copy_work_deadline_refusal_has_no_native_prefix_and_recovers(){
 for mode in 0..3{let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var node=document.createElement('span'),map=node.attributes,a=document.createAttribute('data-note');a.value='kept';map.setNamedItem(a);var watch=new MutationObserver(function(){});watch.observe(node,{attributes:true,attributeOldValue:true});");p.begin_job();let before=(format!("{:?}",d.nodes),p.state.attributes.len(),p.state.dom_commits);
 if mode==0{p.state.copy_work=0;}else if mode==1{p.state.host_work=0;}else{p.state.execution_deadline=Some(Instant::now());}
 let error=p.runtime.execute("map.removeNamedItemNS(null,'data-note');",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains(if mode==0{"DOM string work"}else if mode==1{"DOM work"}else{"computation time"}),"{error}");
 assert_eq!((format!("{:?}",d.nodes),p.state.attributes.len(),p.state.dom_commits),before);p.state.execution_deadline=None;
 run(&mut d,&mut f,&mut p,"if(map.length!==1||map[0]!==a||a.ownerElement!==node||a.value!=='kept'||watch.takeRecords().length)throw 'failed removal published';if(map.removeNamedItem('data-note')!==a||a.ownerElement!==null||map.length||watch.takeRecords().length!==1)throw 'native removal recovery';");}
}
#[test]
fn named_map_removers_child_script_origin_denial_precedes_conversion_and_removal(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var node=document.createElement('span'),map=node.attributes,a=document.createAttribute('data-note');map.setNamedItem(a);var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var w=frame.contentWindow,call=w.Function('f','m','k','return f.call(m,k);'),saved=NamedNodeMap.prototype.removeNamedItem,calls=0,key={toString:function(){calls++;return 'data-note';}};
if(call(saved,map,key)!==a||calls!==1)throw 'same origin removal';map.setNamedItem(a);calls=0;
"#);p.set_location(&crate::navigation::address("https://other-map-remove.test/",&crate::navigation::Location::home()).unwrap());let before=(format!("{:?}",d.nodes),p.state.attributes.len(),p.state.dom_commits);assert_eq!(p.console_eval(&mut d,&mut f,"call(saved,map,key);").errors,1);assert!(p.report().contains("origin"),"{}",p.report());assert_eq!((format!("{:?}",d.nodes),p.state.attributes.len(),p.state.dom_commits),before);run(&mut d,&mut f,&mut p,"if(calls||a.ownerElement!==node||saved.call(map,'data-note')!==a||map.length)throw 'denied removal conversion or recovery';");
}
