//! Ordinary native Get retains its actual receiver across exact property keys.
use super::*;
fn fixture()->(Document,Forms,Page){let mut d=crate::html::parse("<!doctype html><html><body></body></html>");d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::new();let location=crate::navigation::address("https://ordinary-get.test/",&crate::navigation::Location::home()).unwrap();p.set_location(&location);p.set_resource_base(&location);assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);run(&mut d,&mut f,&mut p,"var impl=document.implementation,parser=new DOMParser(),owners=[impl,parser];");(d,f,p)}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,s:&str){p.runtime.execute(s,&mut Bridge{doc:d,forms:f,state:&mut p.state}).unwrap();}

#[test]
fn native_ordinary_reflect_get_own_data_ignores_receiver_properties_and_hooks(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var raw=String.fromCharCode(0xD800),symbol=Symbol('read'),value={},receiver=new Proxy({},{get:function(){throw 'receiver Get';},getOwnPropertyDescriptor:function(){throw 'receiver descriptor';}});
for(var owner of owners){for(var key of ['data',raw,symbol])Object.defineProperty(owner,key,{value:value,configurable:true});for(var r of [receiver,undefined,null,0,'primitive',false,Symbol('receiver')])for(var key of ['data',raw,symbol])if(Reflect.get(owner,key,r)!==value)throw 'native data receiver';if(Reflect.get(owner,'missing',receiver)!==undefined)throw 'absent property';}
"#);}

#[test]
fn native_ordinary_reflect_get_own_inherited_accessors_keep_strict_receiver(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var raw=String.fromCharCode(0xD800),symbol=Symbol('get'),count=0,get=function(){'use strict';count++;return this;};for(var owner of owners){var proto=Object.getPrototypeOf(owner);for(var key of ['access',raw,symbol])Object.defineProperty(owner,key,{get:get,configurable:true});for(var r of [undefined,null,17,'x',false,Symbol('r'),{},parser])for(var key of ['access',raw,symbol])if(Reflect.get(owner,key,r)!==r)throw 'own actual receiver';for(var key of ['access',raw,symbol]){delete owner[key];Object.defineProperty(proto,key,{get:get,configurable:true});if(Reflect.get(owner,key,undefined)!==undefined||Reflect.get(owner,key,null)!==null||Reflect.get(owner,key,parser)!==parser)throw 'inherited receiver';delete proto[key];}if(Reflect.get(owner,'access')!==undefined)throw 'delete recovery';}if(count!==66)throw 'single getter per lookup';
"#);}

#[test]
fn native_ordinary_reflect_get_once_conversion_live_mutation_and_abrupt_identity(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
for(var owner of owners){var raw=String.fromCharCode(0xD800),log='',receiver={},key={toString:function(){log+='k';Object.defineProperty(owner,raw,{configurable:true,get:function(){if(this!==receiver)throw 'receiver';log+='g';return 23;}});return raw;}};if(Reflect.get(owner,key,receiver)!==23||log!=='kg')throw 'live key conversion';var marker=new TypeError('author'),caught;try{Reflect.get(owner,{toString:function(){owner.effect=29;throw marker;}},receiver);}catch(e){caught=e;}if(caught!==marker||owner.effect!==29)throw 'key abrupt';Object.defineProperty(owner,'fail',{get:function(){owner.effect=31;throw marker;}});caught=undefined;try{Reflect.get(owner,'fail',receiver);}catch(e){caught=e;}if(caught!==marker||owner.effect!==31)throw 'getter abrupt';}
"#);}

#[test]
fn native_ordinary_reflect_get_factory_methods_shadow_restoration_and_independent_stores(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var r={},make=Reflect.get(impl,'createHTMLDocument',r),parse=Reflect.get(parser,'parseFromString',r);if(make!==DOMImplementation.prototype.createHTMLDocument||parse!==DOMParser.prototype.parseFromString||make.call(impl,'read factory').title!=='read factory'||parse.call(parser,'<title>read parser</title>','text/html').title!=='read parser')throw 'native methods';
Object.defineProperty(impl,'createHTMLDocument',{value:37,configurable:true});Object.defineProperty(parser,'parseFromString',{value:41,configurable:true});if(Reflect.get(impl,'createHTMLDocument',null)!==37||Reflect.get(parser,'parseFromString',undefined)!==41||Reflect.get(new DOMParser(),'parseFromString',r)!==parse)throw 'ordinary shadow';delete impl.createHTMLDocument;delete parser.parseFromString;if(Reflect.get(impl,'createHTMLDocument',r)!==make||Reflect.get(parser,'parseFromString',r)!==parse)throw 'canonical restoration';
"#);}

#[test]
fn native_ordinary_reflect_get_saved_child_origin_and_foreign_receiver_guards(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var w=frame.contentWindow,read=w.Function('o','key','r','return Reflect.get(o,key,r);'),calls=0,r={},key={toString:function(){calls++;return 'borrowed';}};for(var owner of owners)Object.defineProperty(owner,'borrowed',{get:function(){'use strict';calls++;return this;}});if(read(impl,key,r)!==r||read(parser,key,undefined)!==undefined||calls!==4)throw 'borrowed native getter';");
 p.set_location(&crate::navigation::address("https://foreign-get.test/",&crate::navigation::Location::home()).unwrap());for source in ["read(impl,key,r);","read(parser,key,r);"]{p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);let error=p.runtime.execute(source,&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("origin")||error.contains("Security"),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);}
 p.set_location(&crate::navigation::address("https://ordinary-get.test/",&crate::navigation::Location::home()).unwrap());p.begin_job();run(&mut d,&mut f,&mut p,"if(calls!==4||read(impl,'borrowed',r)!==r||read(parser,'borrowed',null)!==null||calls!==6)throw 'authority recovery';");
 // The separate child Window is already a foreign receiver to this native
 // operation. Preserve that guard without invoking unsupported navigation.
 for source in ["Reflect.get(impl,'borrowed',w);","Reflect.get(parser,'borrowed',w);"]{p.begin_job();let error=p.runtime.execute(source,&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("origin")||error.contains("foreign Window"),"{error}");}p.begin_job();run(&mut d,&mut f,&mut p,"if(calls!==6)throw 'foreign receiver getter';");
}

#[test]
fn native_ordinary_reflect_get_runtime_guard_and_fresh_job_recovery(){
 for mode in 0..3{let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var calls=0,r={},key={toString:function(){calls++;return 'guarded';}};Object.defineProperty(parser,'guarded',{get:function(){calls++;return this;}});");p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);p.runtime.constrain_job(if mode==0{0}else{usize::MAX},if mode==1{0}else{usize::MAX},usize::MAX,if mode==2{Instant::now()}else{Instant::now()+Duration::from_secs(30)});let error=p.runtime.execute("Reflect.get(parser,key,r);",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("limit")||error.contains("work")||error.contains("time"),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);p.begin_job();run(&mut d,&mut f,&mut p,"if(calls||Reflect.get(parser,key,r)!==r||calls!==2)throw 'runtime recovery';");}
}
