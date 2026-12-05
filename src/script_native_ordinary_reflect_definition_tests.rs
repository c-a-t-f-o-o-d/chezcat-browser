//! Boolean definitions share the checked ordinary native property store.
use super::*;

fn fixture() -> (Document, Forms, Page) {
    let mut d=crate::html::parse("<!doctype html><html><body></body></html>");d.scripting_enabled=true;
    let mut f=Forms::new(&d);let mut p=Page::new();let location=crate::navigation::address("https://ordinary-definition.test/",&crate::navigation::Location::home()).unwrap();p.set_location(&location);p.set_resource_base(&location);assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);
    run(&mut d,&mut f,&mut p,"var impl=document.implementation,other=impl.createHTMLDocument('other').implementation,parser=new DOMParser(),second=new DOMParser(),owners=[impl,other,parser,second];");(d,f,p)
}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,s:&str){p.runtime.execute(s,&mut Bridge{doc:d,forms:f,state:&mut p.state}).unwrap();}

#[test]
fn native_ordinary_reflect_definition_exact_keys_flags_and_independent_stores(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var raw=String.fromCharCode(0xD800),symbol=Symbol('native'),value={};
for(var i=0;i<owners.length;i++){var owner=owners[i];if(!Reflect.defineProperty(owner,'scalar',{value:i,writable:true,enumerable:true,configurable:true})||!Reflect.defineProperty(owner,raw,{value:value,configurable:true})||!Reflect.defineProperty(owner,symbol,{value:i,enumerable:true}))throw 'definition';
var a=Object.getOwnPropertyDescriptor(owner,'scalar'),b=Object.getOwnPropertyDescriptor(owner,raw),c=Object.getOwnPropertyDescriptor(owner,symbol);if(a.value!==i||!a.writable||!a.enumerable||!a.configurable||b.value!==value||b.writable||b.enumerable||!b.configurable||c.value!==i||c.writable||!c.enumerable||c.configurable)throw 'flags';if(Reflect.ownKeys(owner).length!==3||Object.keys(owner).join(',')!=='scalar'||Object.getOwnPropertySymbols(owner)[0]!==symbol)throw 'keys';}
if(impl.scalar!==0||other.scalar!==1||parser.scalar!==2||second.scalar!==3||Object.hasOwn(new DOMParser(),'scalar'))throw 'independent stores';
"#);
}

#[test]
fn native_ordinary_reflect_definition_accessor_merging_and_throwing_api(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var calls=0,raw=String.fromCharCode(0xD800),symbol=Symbol('accessor');for(var owner of owners)for(var key of ['access',raw,symbol]){var get=function(){calls++;return this;},set=function(v){calls++;};if(!Reflect.defineProperty(owner,key,{get:get,configurable:true})||!Reflect.defineProperty(owner,key,{set:set}))throw 'accessor';var desc=Object.getOwnPropertyDescriptor(owner,key);if(desc.get!==get||desc.set!==set||desc.enumerable||!desc.configurable||calls)throw 'merged descriptor';if(!Reflect.defineProperty(owner,key,{configurable:false})||Reflect.defineProperty(owner,key,{get:undefined})!==false||!Reflect.defineProperty(owner,key,{get:get}))throw 'accessor refusal';var caught;try{Object.defineProperty(owner,key,{get:undefined});}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'Object throws';}
if(calls)throw 'unexpected invocation';if(impl.access!==impl||parser[raw]!==parser||calls!==2)throw 'actual receiver';
"#);
}

#[test]
fn native_ordinary_reflect_definition_frozen_same_value_and_native_factories(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
for(var owner of owners){if(!Reflect.defineProperty(owner,'nan',{value:NaN})||!Reflect.defineProperty(owner,'zero',{value:0})||!Reflect.defineProperty(owner,'nan',{value:NaN})||Reflect.defineProperty(owner,'zero',{value:-0})!==false)throw 'SameValue';Object.preventExtensions(owner);if(Reflect.defineProperty(owner,'absent',{value:1})!==false||Reflect.defineProperty(owner,Symbol(),{})!==false||Reflect.defineProperty(owner,String.fromCharCode(0xD800),{})!==false||!Reflect.defineProperty(owner,'zero',{value:0}))throw 'nonextensible';if(Object.hasOwn(owner,'absent'))throw 'partial definition';}
if(!impl.hasFeature()||other.createHTMLDocument('still native').title!=='still native'||parser.parseFromString('<title>native parser</title>','text/html').title!=='native parser'||second.parseFromString('<p>x</p>','text/html').body.firstChild.textContent!=='x')throw 'native continuity';
"#);
}

#[test]
fn native_ordinary_reflect_definition_conversion_order_live_refusal_and_abrupt_identity(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
for(var owner of [impl,parser]){var log='',key={toString:function(){log+='k';return 'late';}},attrs={get enumerable(){log+='e';return true;},get configurable(){log+='c';return true;},get value(){log+='v';owner.effect=7;Object.preventExtensions(owner);return 9;},get writable(){log+='w';return true;}};if(Reflect.defineProperty(owner,key,attrs)!==false||log!=='kecvw'||owner.effect!==7||Object.hasOwn(owner,'late'))throw 'live refusal and order';}
var marker=new TypeError('author'),caught;try{Reflect.defineProperty(other,{toString:function(){other.effect=11;throw marker;}},{get value(){throw 'late getter';}});}catch(e){caught=e;}if(caught!==marker||other.effect!==11)throw 'key abrupt';caught=undefined;try{Reflect.defineProperty(second,'never',{get value(){second.effect=13;throw marker;}});}catch(e){caught=e;}if(caught!==marker||second.effect!==13||Object.hasOwn(second,'never'))throw 'descriptor abrupt';
"#);
}

#[test]
fn native_ordinary_reflect_definition_saved_child_origin_guard_and_recovery(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var define=frame.contentWindow.Function('target','key','attrs','return Reflect.defineProperty(target,key,attrs);'),calls=0,key={toString:function(){calls++;return 'borrowed';}},attrs={get value(){calls++;return 17;}};if(!define(impl,key,attrs)||!define(parser,key,attrs)||calls!==4)throw 'borrowed native definition';");
    p.set_location(&crate::navigation::address("https://foreign-definition.test/",&crate::navigation::Location::home()).unwrap());
    for source in ["define(impl,key,attrs);","define(parser,key,attrs);"]{p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);let error=p.runtime.execute(source,&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("origin")||error.contains("Security"),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);}
    p.set_location(&crate::navigation::address("https://ordinary-definition.test/",&crate::navigation::Location::home()).unwrap());p.begin_job();run(&mut d,&mut f,&mut p,"if(calls!==4||!define(impl,key,attrs)||!define(parser,key,attrs)||calls!==8||impl.borrowed!==17||parser.borrowed!==17)throw 'authority recovery';");
}

#[test]
fn native_ordinary_reflect_definition_runtime_guard_and_fresh_job_recovery(){
    for mode in 0..3{let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var calls=0,attrs={get value(){calls++;return 19;}};");p.begin_job();let before=(format!("{:?}",d.nodes),p.state.dom_commits);
        p.runtime.constrain_job(if mode==0{0}else{usize::MAX},if mode==1{0}else{usize::MAX},usize::MAX,if mode==2{Instant::now()}else{Instant::now()+Duration::from_secs(30)});
        let error=p.runtime.execute("Reflect.defineProperty(parser,'guarded',attrs);",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("limit")||error.contains("time")||error.contains("work"),"{error}");assert_eq!((format!("{:?}",d.nodes),p.state.dom_commits),before);
        p.begin_job();run(&mut d,&mut f,&mut p,"if(calls||Object.hasOwn(parser,'guarded'))throw 'runtime guard effects';if(!Reflect.defineProperty(parser,'guarded',attrs)||calls!==1||parser.guarded!==19)throw 'runtime recovery';");
    }
}
