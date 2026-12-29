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
fn dom_implementation_enumeration_uses_actual_own_and_live_prototype_keys() {
    check(r#"
var impl=document.implementation,other=impl.createHTMLDocument('inert').implementation,P=DOMImplementation.prototype;
var calls=0,s=Symbol('prototype marker'),saved=Object.getOwnPropertyDescriptor(P,'hasFeature');
Object.defineProperty(P,'enumerationProbe',{get:function(){calls++;throw 'getter invoked';},enumerable:true,configurable:true});
Object.defineProperty(P,'hiddenProbe',{value:1,enumerable:false,configurable:true});P[s]=1;
function names(owner){var result=[];for(var key in owner)result.push(key);return result;}
for(var owner of [impl,other]){
 if(Object.keys(owner).length||Object.getOwnPropertyNames(owner).length||Reflect.ownKeys(owner).length)throw 'native own keys';
 var keys=names(owner);
 for(var name of ['hasFeature','createHTMLDocument','createDocumentType','createDocument','enumerationProbe']){
  if(keys.indexOf(name)<0||keys.indexOf(name)!==keys.lastIndexOf(name))throw 'inherited enumerable key';
 }
 if(keys.indexOf('hiddenProbe')>=0||keys.indexOf('constructor')>=0||calls)throw 'enumerability or getter';
}
delete P.hasFeature;
if(names(impl).indexOf('hasFeature')>=0||names(other).indexOf('hasFeature')>=0||saved.value.call(impl)!==true)throw 'deleted prototype key';
Object.defineProperty(P,'hasFeature',saved);
if(names(impl).indexOf('hasFeature')<0||names(other).indexOf('hasFeature')<0)throw 'restored prototype key';
delete P.enumerationProbe;delete P.hiddenProbe;delete P[s];
if(calls||impl.createHTMLDocument('enumeration complete').title!=='enumeration complete')throw 'native operation after inspection';
"#);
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

#[test]
fn has_feature_evaluates_argument_expressions_without_converting_the_results() {
    check(r#"
var log='';
function arg(k){log+=k;return {toString:function(){throw 'converted';}};}
if(document.implementation.hasFeature(arg('a'),arg('b'),arg('c'))!==true||log!=='abc')throw 'arguments';
"#);
}
