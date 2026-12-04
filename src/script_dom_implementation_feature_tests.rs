//! Legacy feature queries are constant results, not capability declarations.
use super::*;

fn check(source:&str) {
    let mut doc=crate::html::parse("<!doctype html><html><body></body></html>");
    doc.scripting_enabled=true;
    let mut forms=Forms::new(&doc);
    let mut page=Page::new();
    let outcome=page.start(&mut doc,&mut forms,&[Script{node:0,label:"Legacy feature query".into(),source:source.into()}]);
    assert_eq!(outcome.errors,0,"{}",page.report());
}

#[test]
fn dom_implementation_feature_ignores_all_extras_without_conversion_or_capability_lookup() {
    check(r#"
var impl=document.implementation,f=DOMImplementation.prototype.hasFeature,calls=0;
var poison={toString:function(){calls++;throw 'converted';},valueOf:function(){calls++;throw 'converted';}};
for(var args of [[],['XML','2.0'],['unknown-feature','future'],[poison,poison],[Symbol(),null,undefined]]){
 if(f.apply(impl,args)!==true)throw 'constant legacy result';
}
var other=impl.createHTMLDocument('inert');
if(calls||other.implementation===impl||other.implementation.hasFeature(poison)!==true||f.call(other.implementation,poison)!==true||Object.hasOwn(other.implementation,'hasFeature')||Object.getOwnPropertyDescriptor(other.implementation,'hasFeature')!==undefined)throw 'native document ownership';
"#);
}

#[test]
fn dom_implementation_feature_metadata_brands_and_author_shadowing() {
    check(r#"
var impl=document.implementation,P=DOMImplementation.prototype,f=P.hasFeature,d=Object.getOwnPropertyDescriptor(P,'hasFeature');
if(f.name!=='hasFeature'||f.length!==0||!d.writable||!d.enumerable||!d.configurable||d.value!==f||Object.hasOwn(impl,'hasFeature'))throw 'canonical metadata';
var calls=0,poison={toString:function(){calls++;throw 'converted';}};
for(var receiver of [undefined,null,{},document,document.body,Object.create(P)]){
 var caught;try{f.call(receiver,poison);}catch(e){caught=e;}
 if(!(caught instanceof TypeError))throw 'genuine implementation brand';
}
if(calls)throw 'ignored extra conversion';
P.hasFeature=function(){return 'author';};
if(impl.hasFeature()!=='author'||f.call(impl)!==true)throw 'saved native operation';
P.hasFeature=f;
if(impl.hasFeature()!==true)throw 'restored canonical method';
"#);
}

#[test]
fn dom_implementation_factories_have_inherited_methods_on_actual_document_owners() {
    check(r#"
var impl=document.implementation,other=impl.createHTMLDocument('inert'),P=DOMImplementation.prototype;
for(var entry of [['createHTMLDocument',0],['createDocumentType',3],['createDocument',2]]){
 var name=entry[0],f=P[name],d=Object.getOwnPropertyDescriptor(P,name);
 if(f.name!==name||f.length!==entry[1]||!d.writable||!d.enumerable||!d.configurable||d.value!==f)throw 'factory prototype metadata';
 for(var owner of [impl,other.implementation]){
  if(owner[name]!==f||Object.hasOwn(owner,name)||Object.getOwnPropertyDescriptor(owner,name)!==undefined)throw 'inherited factory method';
 }
 var caught;try{f.call({},null,'root');}catch(e){caught=e;}
 if(!(caught instanceof TypeError))throw 'factory native brand';
}
var made=P.createHTMLDocument.call(other.implementation,'saved HTML'),kind=P.createDocumentType.call(impl,'root','',''),xml=P.createDocument.call(other.implementation,null,'root',kind);
if(made.title!=='saved HTML'||made===other||xml.documentElement.localName!=='root'||xml.doctype!==kind||kind.ownerDocument!==xml||other.title!=='inert')throw 'actual native factory ownership';
"#);
}
