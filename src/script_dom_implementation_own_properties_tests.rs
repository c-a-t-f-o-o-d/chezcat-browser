//! Ordinary author properties stay separate from native document factories.
use super::*;
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,s:&str){assert_eq!(p.console_eval(d,f,s).errors,0,"{s}\n{}",p.report());}
fn fixture()->(Document,Forms,Page){let mut d=crate::html::parse("<!doctype html><html><body></body></html>");d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::new();p.set_location(&crate::navigation::address("https://implementation-own.test/",&crate::navigation::Location::home()).unwrap());assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);run(&mut d,&mut f,&mut p,"var impl=document.implementation,P=DOMImplementation.prototype,other=impl.createHTMLDocument('other').implementation;");(d,f,p)}

#[test]
fn dom_implementation_own_properties_shadow_delete_restore_and_native_owner_independence(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var native=P.hasFeature,make=P.createHTMLDocument;
impl.hasFeature=function(){return 'own';};impl.createHTMLDocument=function(){return 'author';};impl.label='main';other.label='inert';
if(impl.hasFeature()!=='own'||impl.createHTMLDocument()!=='author'||!Object.hasOwn(impl,'hasFeature')||other.hasFeature()!==true||other.createHTMLDocument===impl.createHTMLDocument||impl.label!=='main'||other.label!=='inert'||native.call(impl)!==true||make.call(impl,'native').title!=='native')throw 'native and author separation';
delete impl.hasFeature;delete impl.createHTMLDocument;
if(Object.hasOwn(impl,'hasFeature')||impl.hasFeature!==native||impl.createHTMLDocument!==make||impl.createHTMLDocument('restored').title!=='restored'||document.implementation!==impl)throw 'canonical restoration';
"#);
}

#[test]
fn dom_implementation_own_properties_exact_keys_descriptors_accessors_and_inherited_shadowing(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var calls=0,s=Symbol('own'),value={native:'identity'};impl['raw\ud800']=value;impl['raw\ufffd']=2;impl[s]=3;
Object.defineProperty(impl,'hidden',{value:4,enumerable:false,configurable:true});
Object.defineProperty(impl,'access',{get:function(){if(this!==impl)throw 'receiver';calls++;return this['raw\ud800'];},set:function(v){if(this!==impl)throw 'setter receiver';this['raw\ud800']=v;},enumerable:true,configurable:true});
var d=Object.getOwnPropertyDescriptor(impl,'raw\ud800'),keys=Object.keys(impl),all=Reflect.ownKeys(impl);
if(d.value!==value||!d.writable||!d.enumerable||!d.configurable||keys.join(',')!=='raw\ud800,raw\ufffd,access'||all.length!==5||all[2]!=='hidden'||all[4]!==s||calls||Object.getOwnPropertySymbols(impl)[0]!==s)throw 'exact keys and descriptors';
if(impl.access!==value||calls!==1)throw 'ordinary getter';impl.access='changed';if(impl['raw\ud800']!=='changed'||impl['raw\ufffd']!==2)throw 'ordinary setter exact key';
Object.defineProperty(impl,'hasFeature',{value:7,enumerable:false,configurable:true});var loop=[];for(var name in impl)loop.push(name);if(loop.indexOf('hasFeature')>=0||calls!==1)throw 'nonenumerable own shadows inherited';
delete impl.hasFeature;if(impl.hasFeature!==P.hasFeature)throw 'delete restore';
if(Object.keys(other).length||Object.getOwnPropertyNames(other).length)throw 'independent own stores';
"#);
}

#[test]
fn dom_implementation_own_properties_integrity_and_abrupt_definition_preserve_native_factories(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
impl.marker='kept';Object.freeze(impl);
if(!Object.isFrozen(impl)||Object.isExtensible(impl)||!Object.isSealed(impl))throw 'native ordinary integrity';
var caught=false;try{(function(){'use strict';impl.marker='changed';})();}catch(e){caught=e instanceof TypeError;}if(!caught||impl.marker!=='kept')throw 'frozen write refusal';
caught=false;try{Object.defineProperty(impl,'newKey',{value:1});}catch(e){caught=e instanceof TypeError;}if(!caught||Object.hasOwn(impl,'newKey')||delete impl.marker)throw 'frozen definition and deletion refusal';
if(P.createHTMLDocument.call(impl,'frozen').title!=='frozen'||P.hasFeature.call(impl)!==true)throw 'frozen native owner';
var thrown={},seen=false;try{Object.defineProperty(other,'never',{get get(){throw thrown;}});}catch(e){seen=e===thrown;}if(!seen||Object.hasOwn(other,'never'))throw 'abrupt descriptor has no prefix';
Object.preventExtensions(other);other.newKey=1;if(Object.isExtensible(other)||Object.hasOwn(other,'newKey')||other.hasFeature()!==true)throw 'prevent extension';
"#);
}

#[test]
fn dom_implementation_own_properties_cross_origin_denial_precedes_getters_setters_and_recovers(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var w=frame.contentWindow,calls=0;
Object.defineProperty(impl,'guarded',{get:function(){calls++;return 'native owner';},set:function(v){calls++;},enumerable:true,configurable:true});
var read=w.Function('o','return o.guarded;'),write=w.Function('o','o.guarded=1;'),describe=w.Function('o','return Object.getOwnPropertyDescriptor(o,"guarded");'),keys=w.Function('o','return Object.keys(o);');
if(read(impl)!=='native owner'||describe(impl).get!==Object.getOwnPropertyDescriptor(impl,'guarded').get||keys(impl)[0]!=='guarded')throw 'same origin';write(impl);if(calls!==2)throw 'same origin setter';
"#);
 p.set_location(&crate::navigation::address("https://other-implementation.test/",&crate::navigation::Location::home()).unwrap());
 for source in ["read(impl);","write(impl);","describe(impl);","keys(impl);"]{
  let before=(p.state.retained,p.state.attributes.len(),p.state.dom_commits);assert_eq!(p.console_eval(&mut d,&mut f,source).errors,1);assert!(p.report().contains("origin"),"{}",p.report());assert_eq!((p.state.retained,p.state.attributes.len(),p.state.dom_commits),before);
  run(&mut d,&mut f,&mut p,"if(calls!==2||P.hasFeature.call(impl)!==true||Object.keys(impl)[0]!=='guarded')throw 'native caller recovery';");
 }
}
