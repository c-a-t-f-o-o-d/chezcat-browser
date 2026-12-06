//! Original ordered, generic RegExp formatting and safety witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { Err("Unexpected native read".into()) }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { Err("Unexpected native write".into()) }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { Err("Unexpected native call".into()) }
}
fn succeeds(source: &str) {
    let mut runtime = Runtime::for_test();
    assert_eq!(runtime.execute(source, &mut NoHost).unwrap().to_text(), "ok");
    assert!(runtime.transient_registration_is_empty());
}
#[test]
fn regexp_to_string_generic_receivers_and_exact_missing_values() {
    succeeds(r#"
var f=RegExp.prototype.toString;
if(f.call({source:'a/b',flags:'mi'})!=='/a/b/mi'||f.call({})!=='/undefined/undefined')throw 'generic';
function receiver(){};receiver.source='function';receiver.flags=12;
if(f.call(receiver)!=='/function/12'||f.call({source:null,flags:false})!=='/null/false')throw 'function or primitive property';
for(var value of [undefined,null,true,1,'x',Symbol('x'),1n]){
 var caught=false;try{f.call(value);}catch(e){caught=e.name==='TypeError';}if(!caught)throw 'receiver brand';
}
if(/abc/gi.toString()!=='/abc/gi')throw 'ordinary RegExp';
'ok';"#);
}
#[test]
fn regexp_to_string_orders_get_and_string_hint_conversion() {
    succeeds(r#"
var f=RegExp.prototype.toString, log='', receiver={};
var source={},flags={};
source[Symbol.toPrimitive]=function(h){if(this!==source||h!=='string')throw 'source conversion';log+='S';return 'pattern';};
flags.toString=function(){if(this!==flags)throw 'flags conversion';log+='F';return 'yx';};
Object.defineProperty(receiver,'source',{get:function(){if(this!==receiver)throw 'source receiver';log+='s';return source;}});
Object.defineProperty(receiver,'flags',{get:function(){if(this!==receiver)throw 'flags receiver';log+='f';return flags;}});
if(f.call(receiver)!=='/pattern/yx'||log!=='sSfF')throw 'observable order';
var obj={source:{toString:function(){obj.flags='new';return 'body';}},flags:'old'};
if(f.call(obj)!=='/body/new')throw 'capture flags after source conversion';
'ok';"#);
}
#[test]
fn regexp_to_string_preserves_abrupt_identity_and_branded_exec_test() {
    succeeds(r#"
var f=RegExp.prototype.toString, marker={}, count=0, obj={};
Object.defineProperty(obj,'source',{get:function(){throw marker;}});
Object.defineProperty(obj,'flags',{get:function(){count++;return '';}});
try{f.call(obj);throw 'missing throw';}catch(e){if(e!==marker)throw 'identity';}
if(count)throw 'late Get';
obj={source:{toString:function(){throw marker;}},get flags(){count++;return '';}};
try{f.call(obj);throw 'missing coercion throw';}catch(e){if(e!==marker)throw 'coercion identity';}
if(count)throw 'late coercion Get';
for(var name of ['exec','test']){var caught=false;try{RegExp.prototype[name].call({source:'a',flags:''},{toString:function(){count++;return 'a';}});}catch(e){caught=e.name==='TypeError';}if(!caught||count)throw 'exec test brand before conversion';}
var bad=false;try{f.call({source:Symbol('x'),flags:''});}catch(e){bad=e.name==='TypeError';}if(!bad)throw 'implicit Symbol';
if(f.call({source:'recovered',flags:''})!=='/recovered/')throw 'recover';
'ok';"#);
}
#[test]
fn regexp_to_string_keeps_exact_utf16_and_live_proxy_gets() {
    succeeds(r#"
var f=RegExp.prototype.toString, source='\ud800x',flags='\udc00',result=f.call({source:source,flags:flags});
if(result.length!==5||result.charCodeAt(1)!==0xd800||result.charCodeAt(4)!==0xdc00)throw 'exact units';
var log='',target={source:'p',flags:'q'},p=new Proxy(target,{get:function(t,k,r){if(r!==p)throw 'proxy receiver';log+=k+';';return t[k];}});
if(f.call(p)!=='/p/q'||log!=='source;flags;')throw 'live Proxy';
var rev=Proxy.revocable({},{});rev.revoke();var caught=false;try{f.call(rev.proxy);}catch(e){caught=e.name==='TypeError';}if(!caught)throw 'revoked';
'ok';"#);
}

#[test]
fn regexp_to_string_native_denial_unwinds_without_host_reads_and_recovers() {
    let mut runtime = Runtime::for_test();
    let error = runtime.regexp_to_string(Value::Host(42), &mut NoHost).unwrap_err();
    assert!(error.exception.is_none(), "native capability refusal remains fatal");
    assert!(runtime.transient_registration_is_empty());
    runtime.begin_job();
    assert_eq!(runtime.execute("RegExp.prototype.toString.call({source:'ok',flags:''});", &mut NoHost).unwrap().to_text(), "/ok/");
}

#[test]
fn regexp_to_string_fatal_work_guard_preserves_effects_and_fresh_job_recovery() {
    let mut runtime = Runtime::for_test();
    runtime.execute("var hits=0,caught=0,finalized=0,after=0,obj={get source(){hits++;while(true){}},get flags(){after++;return '';}};", &mut NoHost).unwrap();
    let steps = runtime.limits.steps;
    runtime.limits.steps = 2048;
    runtime.begin_job();
    let error = runtime.execute("try{RegExp.prototype.toString.call(obj);}catch(e){caught++;}finally{finalized++;}after++;", &mut NoHost).unwrap_err();
    assert!(error.contains("Execution step limit reached"), "{error}");
    assert!(runtime.transient_registration_is_empty());
    assert_eq!(runtime.call_depth, 0);
    runtime.limits.steps = steps;
    runtime.begin_job();
    runtime.execute("if(hits!==1||caught||finalized||after)throw 'fatal partial effects';if(RegExp.prototype.toString.call({source:'fresh',flags:''})!=='/fresh/')throw 'recovery';", &mut NoHost).unwrap();
    assert!(runtime.transient_registration_is_empty());
}
