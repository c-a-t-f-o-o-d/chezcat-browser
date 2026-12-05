//! Ordinary native targets and receivers share checked Boolean Set outcomes.
use super::*;
fn fixture()->(Document,Forms,Page){let mut d=crate::html::parse("<!doctype html><html><body></body></html>");d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::new();let location=crate::navigation::address("https://ordinary-set.test/",&crate::navigation::Location::home()).unwrap();p.set_location(&location);p.set_resource_base(&location);assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);run(&mut d,&mut f,&mut p,"var impl=document.implementation,parser=new DOMParser(),owners=[impl,parser];");(d,f,p)}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,s:&str){p.runtime.execute(s,&mut Bridge{doc:d,forms:f,state:&mut p.state}).unwrap();}

#[test]
fn native_ordinary_reflect_set_default_receiver_exact_keys_and_descriptor_flags(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var raw=String.fromCharCode(0xD800),symbol=Symbol('set'),value={};for(var owner of owners)for(var key of ['data',raw,symbol]){if(!Reflect.set(owner,key,value)||owner[key]!==value)throw 'default receiver';var desc=Object.getOwnPropertyDescriptor(owner,key);if(desc.value!==value||!desc.writable||!desc.enumerable||!desc.configurable)throw 'new flags';if(!Reflect.set(owner,key,7)||owner[key]!==7)throw 'update';}
if(Object.hasOwn(new DOMParser(),'data')||Object.hasOwn(impl.createHTMLDocument('other').implementation,'data'))throw 'independent stores';
"#);}

#[test]
fn native_ordinary_reflect_set_distinct_ordinary_and_native_receiver_descriptors(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var raw=String.fromCharCode(0xD800),symbol=Symbol('receiver');for(var target of [impl,parser,{}])for(var key of ['value',raw,symbol]){Object.defineProperty(target,key,{value:11,writable:true,configurable:true});var receiver=new DOMParser();if(!Reflect.set(target,key,13,receiver)||receiver[key]!==13||target[key]!==11)throw 'native receiver';Object.defineProperty(receiver,key,{writable:false});if(Reflect.set(target,key,17,receiver)!==false||receiver[key]!==13)throw 'receiver readonly';var count=0,access=new DOMParser();Object.defineProperty(access,key,{get:function(){count++;throw 'getter';},set:function(){count++;throw 'setter';}});if(Reflect.set(target,key,19,access)!==false||count)throw 'receiver accessor';var frozen=new DOMParser();Object.preventExtensions(frozen);if(Reflect.set(target,key,23,frozen)!==false||Object.hasOwn(frozen,key))throw 'receiver nonextensible';var ordinary={};if(!Reflect.set(target,key,29,ordinary)||ordinary[key]!==29||target[key]!==11)throw 'ordinary receiver';}
"#);}

#[test]
fn native_ordinary_reflect_set_accessors_preserve_actual_receiver_and_abrupt_identity(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var raw=String.fromCharCode(0xD800),symbol=Symbol('setter'),seen,received,calls=0,set=function(v){'use strict';seen=this;received=v;calls++;};for(var owner of owners)for(var key of ['access',raw,symbol]){Object.defineProperty(owner,key,{set:set,configurable:true});for(var receiver of [undefined,null,7,'r',{},parser]){if(!Reflect.set(owner,key,31,receiver)||seen!==receiver||received!==31)throw 'setter receiver';}delete owner[key];var proto=Object.getPrototypeOf(owner);Object.defineProperty(proto,key,{set:set,configurable:true});if(!Reflect.set(owner,key,37,impl)||seen!==impl||received!==37)throw 'inherited setter';delete proto[key];}
if(calls!==42)throw 'setter count';var marker=new TypeError('author');Object.defineProperty(parser,'fail',{set:function(v){impl.effect=v;throw marker;}});var caught;try{Reflect.set(parser,'fail',41,impl);}catch(e){caught=e;}if(caught!==marker||impl.effect!==41)throw 'setter abrupt';
"#);}

#[test]
fn native_ordinary_reflect_set_refusals_conversion_order_and_native_continuity(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
for(var owner of owners){for(var receiver of [undefined,null,0,false,'x',Symbol()])if(Reflect.set(owner,'absent',1,receiver)!==false)throw 'primitive data receiver';Object.defineProperty(owner,'frozen',{value:7});if(Reflect.set(owner,'frozen',7)!==false||Reflect.set(owner,'frozen',9,{})!==false)throw 'readonly target';var calls=0,key={toString:function(){calls++;Object.preventExtensions(owner);return 'late';}};if(Reflect.set(owner,key,11)!==false||calls!==1||Object.hasOwn(owner,'late'))throw 'live conversion';var marker={},caught;try{Reflect.set(owner,{toString:function(){calls++;throw marker;}},13);}catch(e){caught=e;}if(caught!==marker||calls!==2)throw 'key abrupt';}
if(impl.createHTMLDocument('native').title!=='native'||parser.parseFromString('<title>native</title>','text/html').title!=='native')throw 'native continuity';
"#);}

#[test]
fn native_ordinary_reflect_set_saved_child_authority_and_fresh_recovery(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var write=frame.contentWindow.Function('o','key','v','r','return Reflect.set(o,key,v,r);'),calls=0,key={toString:function(){calls++;return 'borrowed';}};if(!write(impl,key,17,impl)||!write({},key,19,parser)||calls!==2)throw 'borrowed native Set';");
 p.set_location(&crate::navigation::address("https://foreign-set.test/",&crate::navigation::Location::home()).unwrap());for source in ["write(impl,key,23,{});","write({},key,23,parser);"]{p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);let error=p.runtime.execute(source,&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("origin")||error.contains("Security"),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);}
 p.set_location(&crate::navigation::address("https://ordinary-set.test/",&crate::navigation::Location::home()).unwrap());p.begin_job();run(&mut d,&mut f,&mut p,"if(calls!==3||impl.borrowed!==17||parser.borrowed!==19)throw 'prior key effect only';if(!write(impl,'borrowed',29,impl)||!write({},'borrowed',31,parser)||impl.borrowed!==29||parser.borrowed!==31)throw 'authority recovery';");
}

#[test]
fn native_ordinary_reflect_set_runtime_guards_do_not_commit_and_recover(){
 for mode in 0..3{let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var calls=0,key={toString:function(){calls++;return 'guarded';}};");p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);p.runtime.constrain_job(if mode==0{0}else{usize::MAX},if mode==1{0}else{usize::MAX},usize::MAX,if mode==2{Instant::now()}else{Instant::now()+Duration::from_secs(30)});let error=p.runtime.execute("Reflect.set(parser,key,37);",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("limit")||error.contains("work")||error.contains("time"),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);p.begin_job();run(&mut d,&mut f,&mut p,"if(calls||Object.hasOwn(parser,'guarded'))throw 'guard effects';if(!Reflect.set(parser,key,37)||calls!==1||parser.guarded!==37)throw 'fresh Set';");}
}
