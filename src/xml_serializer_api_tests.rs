//! XMLSerializer as an interface.
use super::*;
use super::super::{transient_roots::COLLECT_FOR_EVERY_OBJECT, Host};

struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { Err("No host read".into()) }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { Err("No host write".into()) }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { Err("No host call".into()) }
}

fn run(source: &str) {
    let mut runtime = Runtime::for_test();
    runtime.execute(source, &mut NoHost).unwrap_or_else(|error| panic!("{error}"));
}

#[test]
fn the_interface_has_a_constructor_and_one_method() {
    run(r#"
var P=XMLSerializer.prototype,s=new XMLSerializer();function is(a,b,what){if(a!==b)throw what+': '+String(a);}
is(typeof XMLSerializer,'function','type');is(XMLSerializer.length,0,'length');is(XMLSerializer.name,'XMLSerializer','name');
is(Object.getPrototypeOf(s),P,'prototype');is(s.constructor,XMLSerializer,'constructor');is(Object.prototype.toString.call(s),'[object XMLSerializer]','tag');
var d=Object.getOwnPropertyDescriptor(P,'serializeToString');is(d.writable&&d.enumerable&&d.configurable,true,'method');is(d.value.length,1,'arguments');
is(Object.getOwnPropertyNames(P).sort().join(),'constructor,serializeToString','members');
function refused(f,what){var e=null;try{f();}catch(x){e=x;}is(e instanceof TypeError,true,what);}
refused(function(){XMLSerializer();},'call');refused(function(){s.serializeToString();},'no argument');
[null,undefined,{},{nodeType:1},'<a/>',1,s].forEach(function(value){refused(function(){s.serializeToString(value);},'argument '+String(value));});
[{},P,Object.create(s),null].forEach(function(value){refused(function(){P.serializeToString.call(value,null);},'receiver');});
class Mine extends XMLSerializer{more(){return 1;}}var m=new Mine();is(m.more(),1,'subclass');is(m instanceof XMLSerializer,true,'instance');
refused(function(){m.serializeToString(1);},'the receiver of a subclass is genuine');
function Target(){}Target.prototype=Array.prototype;is(Object.getPrototypeOf(Reflect.construct(XMLSerializer,[],Target)),Array.prototype,'new.target');
"#);
}

#[test]
fn a_prototype_from_a_getter_outlives_a_collection() {
    let mut runtime = Runtime::for_test();
    COLLECT_FOR_EVERY_OBJECT.set(true);
    let result = runtime.execute(r#"
var target=function(){}.bind(null);Object.defineProperty(target,'prototype',{get:function(){return {mark:'prototype'};}});
var made=Reflect.construct(XMLSerializer,[],target);if(made.mark!=='prototype')throw 'prototype';
for(var i=0;i<20;i++)({});if(Object.getPrototypeOf(made).mark!=='prototype')throw 'collected';
"#, &mut NoHost);
    COLLECT_FOR_EVERY_OBJECT.set(false);
    result.unwrap_or_else(|error| panic!("{error}"));
}
