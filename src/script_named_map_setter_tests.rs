//! Checked native NamedNodeMap setters preserve live Attr identities.
use super::*;

#[test]
fn named_map_setters_metadata_brands_inuse_and_main_native_storage(){
 let(mut doc,mut forms,mut page)=fixture();run(&mut doc,&mut forms,&mut page,r#"
var node=document.createElement('span'),other=document.createElement('span'),map=node.attributes,P=NamedNodeMap.prototype,calls=0;
var poison={toString:function(){calls++;throw 'converted';},valueOf:function(){calls++;throw 'converted';}};
for(var name of ['setNamedItem','setNamedItemNS']){
 var method=P[name],desc=Object.getOwnPropertyDescriptor(P,name);
 if(method.name!==name||method.length!==1||!desc.writable||!desc.enumerable||!desc.configurable||Object.hasOwn(map,name))throw 'native prototype metadata';
 for(var fake of [null,undefined,{},Object.create(P),node]){var caught;try{method.call(fake,poison);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'genuine map brand';}
 for(var args of [[],[poison],[null]]){var caught;try{method.apply(map,args);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'genuine Attr and arity';}
 var attr=document.createAttribute('data-'+name.toLowerCase());attr.value='raw\ud800';
 if(method.call(map,attr,poison)!==null||map.getNamedItem(attr.name)!==attr||attr.ownerElement!==node||attr.ownerDocument!==document||attr.value.charCodeAt(3)!==0xd800)throw 'main attachment';
 var caught;try{method.call(other.attributes,attr);}catch(e){caught=e;}if(!(caught instanceof DOMException)||caught.name!=='InUseAttributeError'||attr.ownerElement!==node||other.attributes.length)throw 'typed in-use';
 if(method.call(map,attr)!==attr)throw 'same identity return';
 P[name]=function(){return 'author';};if(map[name]()!=='author'||method.call(map,attr)!==attr)throw 'saved native method';Object.defineProperty(P,name,desc);
}
if(calls||map.length!==2)throw 'no author argument conversion';
"#);
}

#[test]
fn named_map_setters_copy_work_deadline_refusal_has_no_prefix_and_recovers(){
 for mode in 0..3 {let(mut doc,mut forms,mut page)=fixture();run(&mut doc,&mut forms,&mut page,"var node=document.createElement('span'),map=node.attributes,attr=document.createAttribute('data-note');attr.value='kept';var watch=new MutationObserver(function(){});watch.observe(node,{attributes:true});");
  page.begin_job();let before=(format!("{:?}",doc.nodes),page.state.attributes.len(),page.state.dom_commits);
  if mode==0{page.state.copy_work=0;}else if mode==1{page.state.host_work=0;}else{page.state.execution_deadline=Some(Instant::now());}
  let error=page.runtime.execute("map.setNamedItemNS(attr);",&mut Bridge{doc:&mut doc,forms:&mut forms,state:&mut page.state}).unwrap_err();
  assert!(error.contains(if mode==0{"DOM string work"}else if mode==1{"DOM work"}else{"computation time"}),"{error}");
  assert_eq!((format!("{:?}",doc.nodes),page.state.attributes.len(),page.state.dom_commits),before);page.state.execution_deadline=None;
  run(&mut doc,&mut forms,&mut page,"if(map.length||attr.ownerElement!==null||attr.value!=='kept'||watch.takeRecords().length)throw 'failed transfer published';if(map.setNamedItem(attr)!==null||map[0]!==attr||attr.ownerElement!==node||watch.takeRecords().length!==1)throw 'transfer recovery';");
 }
}

#[test]
fn named_map_setters_child_script_origin_denial_precedes_transfer_and_recovers(){
 let(mut doc,mut forms,mut page)=fixture();run(&mut doc,&mut forms,&mut page,r#"
var node=document.createElement('span'),map=node.attributes,attr=document.createAttribute('data-note'),frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var w=frame.contentWindow,call=w.Function('f','m','a','return f.call(m,a);'),saved=NamedNodeMap.prototype.setNamedItem;
if(call(saved,map,attr)!==null||map[0]!==attr)throw 'same origin setter';node.removeAttributeNode(attr);
"#);
 page.set_location(&crate::navigation::address("https://other-map.test/",&crate::navigation::Location::home()).unwrap());
 let before=(format!("{:?}",doc.nodes),page.state.attributes.len(),page.state.dom_commits);
 assert_eq!(page.console_eval(&mut doc,&mut forms,"call(saved,map,attr);").errors,1);assert!(page.report().contains("origin"),"{}",page.report());
 assert_eq!((format!("{:?}",doc.nodes),page.state.attributes.len(),page.state.dom_commits),before);
 run(&mut doc,&mut forms,&mut page,"if(map.length||attr.ownerElement!==null||saved.call(map,attr)!==null||map[0]!==attr)throw 'native caller recovery';");
}
fn fixture()->(Document,Forms,Page){let mut doc=crate::html::parse("<!doctype html><html><body><div id=mount></div><input id=field value=seed></body></html>");doc.scripting_enabled=true;let mut forms=Forms::new(&doc);let mut page=Page::new();page.set_location(&crate::navigation::address("https://inert-attachment.test/source",&crate::navigation::Location::home()).unwrap());assert_eq!(page.start(&mut doc,&mut forms,&[]).errors,0);(doc,forms,page)}
fn run(doc:&mut Document,forms:&mut Forms,page:&mut Page,source:&str){assert_eq!(page.console_eval(doc,forms,source).errors,0,"{source}\n{}",page.report());}
#[test]
fn named_map_setters_same_identity_replacement_removal_values_documents_and_observers(){
 let(mut doc,mut forms,mut page)=fixture();run(&mut doc,&mut forms,&mut page,r#"
var owner=document.implementation.createHTMLDocument('owner'),other=document.implementation.createDocument(null,''),node=owner.createElement('span'),a=other.createAttribute('data-note'),watch=new MutationObserver(function(){}),map=node.attributes;watch.observe(node,{attributes:true,attributeOldValue:true});a.value='\ud800';if(node.attributes.setNamedItem(a)!==null||a.ownerElement!==node||a.ownerDocument!==owner||node.getAttributeNode('data-note')!==a||map[0]!==a||map.length!==1||node.getAttribute('data-note').charCodeAt(0)!==0xd800)throw 'genuine inert attachment';
var records=watch.takeRecords();if(records.length!==1||records[0].target!==node||records[0].oldValue!==null||records[0].attributeName!=='data-note')throw 'new attachment observation';
var b=other.createAttribute('data-note');b.value='second';if(node.attributes.setNamedItemNS(b)!==a||a.ownerElement!==null||a.ownerDocument!==owner||a.value.charCodeAt(0)!==0xd800||b.ownerElement!==node||b.ownerDocument!==owner||node.getAttributeNode('data-note')!==b||map[0]!==b||map.length!==1)throw 'replaced actual Attr identity and value';records=watch.takeRecords();if(records.length!==1||records[0].oldValue.charCodeAt(0)!==0xd800)throw 'replacement old units';
if(node.attributes.setNamedItem(b)!==b||watch.takeRecords().length)throw 'same identity no extra record';b.value='third';records=watch.takeRecords();if(records.length!==1||records[0].oldValue!=='second'||node.getAttribute('data-note')!=='third')throw 'attached setter shares real inert source';if(node.removeAttributeNode(b)!==b||b.ownerElement!==null||b.ownerDocument!==owner||b.value!=='third'||map.length||node.getAttributeNode('data-note')!==null)throw 'same removal identity';records=watch.takeRecords();if(records.length!==1||records[0].oldValue!=='third')throw 'removal old value';
"#);
}
#[test]
fn named_map_setters_namespace_prefix_replacement_foreign_owner_and_xml_case_are_actual(){
 let(mut doc,mut forms,mut page)=fixture();run(&mut doc,&mut forms,&mut page,r#"
var xml=document.implementation.createDocument('urn:element','e:Root'),node=xml.documentElement,other=document.implementation.createHTMLDocument('other'),a=other.createAttributeNS('urn:attribute','p:Case');a.value='first';if(node.attributes.setNamedItemNS(a)!==null||node.getAttributeNodeNS('urn:attribute','Case')!==a||a.ownerDocument!==xml||a.ownerElement!==node||a.name!=='p:Case')throw 'actual foreign element attribute';
var b=other.createAttributeNS('urn:attribute','q:Case');b.value='second';if(node.attributes.setNamedItem(b)!==a||node.attributes.length!==1||node.attributes[0]!==b||b.name!=='q:Case'||b.prefix!=='q'||a.name!=='p:Case'||a.value!=='first'||a.ownerElement!==null||a.ownerDocument!==xml||node.getAttributeNodeNS('urn:attribute','Case')!==b)throw 'expanded-name replacement changes QName without rewriting old Attr';b.value='changed';if(node.getAttributeNodeNS('urn:attribute','Case').value!=='changed')throw 'foreign attached value remains genuine data';
var htmlNS='http://www.w3.org/1999/xhtml',element=xml.createElementNS(htmlNS,'div'),mixed=xml.createAttribute('MiXeD');mixed.value='case';element.attributes.setNamedItem(mixed);if(element.getAttribute('MiXeD')!=='case'||element.getAttribute('mixed')!==null||element.getAttributeNode('MiXeD')!==mixed||element.getAttributeNode('mixed')!==null)throw 'XML owner preserves HTML namespace attribute case';element.setAttribute('OtHeR','value');if(element.getAttribute('OtHeR')!=='value'||element.getAttribute('other')!==null)throw 'ordinary setter uses actual owner kind';
var node2=xml.createElementNS(htmlNS,'Other');node2.setAttribute('data-old','raw');var replacement=other.createAttribute('data-old');replacement.value='new';var previous=node2.attributes.setNamedItem(replacement);if(!(previous instanceof Attr)||previous.ownerElement!==null||previous.ownerDocument!==xml||previous.name!=='data-old'||previous.value!=='raw'||node2.getAttributeNode('data-old')!==replacement||replacement.ownerDocument!==xml)throw 'uncached replaced Attr is real';
"#);
}
