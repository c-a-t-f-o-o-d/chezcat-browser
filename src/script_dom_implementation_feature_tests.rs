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
