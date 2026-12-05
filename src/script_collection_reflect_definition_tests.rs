//! Real native collection definitions distinguish refusal from abrupt errors.
use super::*;

fn fixture() -> (Document, Forms, Page) {
    let mut doc=crate::html::parse("<!doctype html><html><body><p id=named></p></body></html>");doc.scripting_enabled=true;
    let mut forms=Forms::new(&doc);let mut page=Page::new();let location=crate::navigation::address("https://named-collection.test/source",&crate::navigation::Location::home()).unwrap();page.set_location(&location);page.set_resource_base(&location);assert_eq!(page.start(&mut doc,&mut forms,&[]).errors,0);(doc,forms,page)
}
fn run(doc:&mut Document,forms:&mut Forms,page:&mut Page,source:&str) {
    page.runtime.execute(source,&mut Bridge{doc,forms,state:&mut page.state}).unwrap();
}

#[test]
fn collection_reflect_definition_main_inert_child_indices_names_and_throwing_api() {
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var inert=document.implementation.createHTMLDocument('inert'),frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var child=frame.contentDocument;
for(var owner of [document,inert]){var node=owner.createElement('aside');node.id='definedName';owner.body.appendChild(node);var list=owner.body.children;
for(var key of ['0','9','4294967294'])if(Reflect.defineProperty(list,key,{value:node})!==false)throw 'indexed refusal';
if(Reflect.defineProperty(list,'definedName',{value:1})!==false||list.definedName!==node)throw 'named refusal';var caught;try{Object.defineProperty(list,'definedName',{value:1});}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'Object still throws';
node.id='01';if(Reflect.defineProperty(list,'01',{})!==false)throw 'noncanonical named';node.id='4294967295';if(Reflect.defineProperty(list,'4294967295',{get:function(){}})!==false)throw 'nonindex named';
if(!Reflect.defineProperty(list,'marker',{value:node,configurable:true})||list.marker!==node||list.marker.ownerDocument!==owner)throw 'real expando identity';}
var childList=child.body.children;if(Reflect.defineProperty(childList,'0',{value:1})!==false||!Reflect.defineProperty(childList,'marker',{value:child.body})||childList.marker!==child.body||childList.marker.ownerDocument!==child)throw 'real child collection';
"#);
}

#[test]
fn collection_reflect_definition_scalar_raw_symbol_descriptors_and_frozen_refusals() {
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),list=owner.body.children,raw=String.fromCharCode(0xD800),symbol=Symbol('defined'),calls=0,get=function(){calls++;return 7;},set=function(){calls++;};
for(var key of ['ordinary',raw,symbol]){if(!Reflect.defineProperty(list,key,{get:get,configurable:true})||!Reflect.defineProperty(list,key,{set:set}))throw 'accessor definition';var desc=Object.getOwnPropertyDescriptor(list,key);if(desc.get!==get||desc.set!==set||desc.enumerable||!desc.configurable||calls)throw 'descriptor';
if(!Reflect.defineProperty(list,key,{configurable:false})||Reflect.defineProperty(list,key,{get:undefined})!==false||!Reflect.defineProperty(list,key,{get:get}))throw 'frozen accessor';}
var frozen=Symbol('frozen');if(!Reflect.defineProperty(list,frozen,{value:NaN})||!Reflect.defineProperty(list,frozen,{value:NaN})||Reflect.defineProperty(list,frozen,{value:0})!==false)throw 'frozen data';
"#);
}

#[test]
fn collection_reflect_definition_key_descriptor_order_live_support_and_abrupt_identity() {
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),node=owner.createElement('p'),list=owner.body.children,raw=String.fromCharCode(0xD800),log='',key={toString:function(){log+='k';return raw;}};
var attrs={get enumerable(){log+='e';return true;},get configurable(){log+='c';return true;},get value(){log+='v';node.id=raw;owner.body.appendChild(node);return 1;},get writable(){log+='w';return true;}};
if(Reflect.defineProperty(list,key,attrs)!==false||log!=='kecvw'||list[raw]!==node)throw 'live insertion';
log='';if(!Reflect.defineProperty(list,key,{get value(){log+='v';owner.body.removeChild(node);return 17;}})||log!=='kv'||list[raw]!==17)throw 'live removal';
var marker=new TypeError('author'),caught;try{Reflect.defineProperty(list,{toString:function(){list.effect=23;throw marker;}},{get value(){throw 'late';}});}catch(e){caught=e;}if(caught!==marker||list.effect!==23)throw 'key abrupt';
caught=undefined;try{Reflect.defineProperty(list,'never',{get value(){list.effect=29;throw marker;}});}catch(e){caught=e;}if(caught!==marker||list.effect!==29||Object.hasOwn(list,'never'))throw 'descriptor abrupt';
"#);
}

#[test]
fn collection_reflect_definition_supported_names_ignore_prototype_hiding_but_keep_own_expandos() {
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var owner=document.implementation.createHTMLDocument('owner'),node=owner.createElement('p'),list=owner.body.children,raw=String.fromCharCode(0xD800),P=HTMLCollection.prototype,calls=0;
Object.defineProperty(P,'hiddenName',{get:function(){calls++;throw 'prototype getter';},configurable:true});node.id='hiddenName';owner.body.appendChild(node);if(Reflect.defineProperty(list,'hiddenName',{value:1})!==false||calls)throw 'hidden supported name';delete P.hiddenName;
node.id=raw;Object.defineProperty(P,raw,{get:function(){calls++;throw 'raw prototype getter';},configurable:true});if(Reflect.defineProperty(list,raw,{value:1})!==false||calls)throw 'hidden raw name';delete P[raw];
node.id='other';if(!Reflect.defineProperty(list,'own',{value:31,writable:true,configurable:true}))throw 'ordinary setup';node.id='own';if(!Reflect.defineProperty(list,'own',{value:37})||list.own!==37)throw 'own property wins';delete list.own;if(list.own!==node||Reflect.defineProperty(list,'own',{value:41})!==false)throw 'named recovery';
"#);
}

#[test]
fn collection_reflect_definition_saved_child_authority_refusal_and_fresh_recovery() {
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var list=document.body.children,frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var w=frame.contentWindow,define=w.Function('list','key','attrs','return Reflect.defineProperty(list,key,attrs);'),calls=0,key={toString:function(){calls++;return 'borrowed';}},attrs={get value(){calls++;return 43;}};if(!define(list,key,attrs)||list.borrowed!==43||calls!==2)throw 'borrowed native definition';");
    p.set_location(&crate::navigation::address("https://foreign-collection.test/source",&crate::navigation::Location::home()).unwrap());p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);
    let error=p.runtime.execute("define(list,key,attrs);",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("origin")||error.contains("Security"),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);
    p.set_location(&crate::navigation::address("https://named-collection.test/source",&crate::navigation::Location::home()).unwrap());p.begin_job();run(&mut d,&mut f,&mut p,"if(calls!==2)throw 'forbidden hooks';if(define(list,key,attrs)!==true||calls!==4||list.borrowed!==43)throw 'authority recovery';");
}

#[test]
fn collection_reflect_definition_work_deadline_refusal_and_fresh_job_recovery() {
    for expired in [false,true] {
        let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var owner=document.implementation.createHTMLDocument('owner'),list=owner.body.children,calls=0,attrs={get value(){calls++;return 47;}};");p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);
        if expired {p.state.execution_deadline=Some(Instant::now());} else {p.state.host_work=0;}
        let error=p.runtime.execute("Reflect.defineProperty(list,'guarded',attrs);",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains(if expired{"computation time"}else{"work"}),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);
        // Both host guards are checked by the native application, after the
        // prescribed descriptor conversion. Preserve that completed effect.
        p.state.execution_deadline=None;p.begin_job();run(&mut d,&mut f,&mut p,"if(calls!==1||Object.hasOwn(list,'guarded'))throw 'prior descriptor effects';var prior=calls;if(!Reflect.defineProperty(list,'guarded',attrs)||calls!==prior+1||list.guarded!==47)throw 'fresh definition recovery';");
    }
}
