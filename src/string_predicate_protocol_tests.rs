//! Original IsRegExp, well-known match identity and ordered search witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("predicate native read") }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("predicate native write") }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("predicate native call") }
}
fn clean(r:&Runtime){assert!(r.transient_registration_is_empty());assert_eq!(r.call_depth,0);}
fn check(source:&str){let mut r=Runtime::for_capacity_test();r.execute(source,&mut NoHost).unwrap();clean(&r);}
#[test]
fn string_predicate_protocol_match_symbol_descriptor_and_agent_identity() {
    let mut r=Runtime::for_capacity_test();
    r.execute("var savedMatch=Symbol.match;var d=Object.getOwnPropertyDescriptor(Symbol,'match');if(typeof savedMatch!=='symbol'||savedMatch.description!=='Symbol.match'||d.value!==savedMatch||d.writable||d.enumerable||d.configurable||Symbol.keyFor(savedMatch)!==undefined||Symbol.for('Symbol.match')===savedMatch)throw 'well-known identity';",&mut NoHost).unwrap();
    let realm=r.allocate_intrinsic_realm().unwrap();
    let child=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,"Symbol")).unwrap();
    r.define_global("ChildSymbol",child).unwrap();
    r.execute("if(ChildSymbol.match!==savedMatch||Symbol.match!==savedMatch)throw 'shared agent key';",&mut NoHost).unwrap();clean(&r);
}
#[test]
fn string_predicate_protocol_regexp_brand_present_override_and_boolean_values() { check(r#"
for(var method of ['includes','startsWith','endsWith']){
 var later=0,position={valueOf:function(){later++;return 0;}},caught=undefined;
 try{'abc'[method](/a/,position);}catch(e){caught=e;}if(!(caught instanceof TypeError)||later)throw 'actual RegExp';
 var re=/a/;re[Symbol.match]=false;if(!'/a/'[method](re))throw 'false override permits ToString';
 for(var flag of [false,0,NaN,'',null,undefined]){var calls=0,needle={[Symbol.match]:flag,toString:function(){calls++;return 'a';}};if(!'a'[method](needle)||calls!==1)throw 'false override';}
 for(var flag of [true,1,'yes',{},Symbol()]){var calls=0,needle={[Symbol.match]:flag,toString:function(){calls++;throw 'unexpected needle';}},caught=undefined;
  try{'a'[method](needle,position);}catch(e){caught=e;}if(!(caught instanceof TypeError)||calls||later)throw 'truthy rejection';}
 var flag={valueOf:function(){throw 'Boolean must not coerce';},toString:function(){throw 'Boolean must not stringify';}},caught=undefined;
 try{'a'[method]({[Symbol.match]:flag});}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'object Boolean';
}
"#); }
#[test]
fn string_predicate_protocol_receiver_match_needle_position_order_once() { check(r#"
for(var method of ['includes','startsWith','endsWith']){
 var trace='',receiver={toString:function(){trace+='r';return 'aba';}},needle={get [Symbol.match](){trace+='m';return false;},[Symbol.toPrimitive]:function(h){if(this!==needle||h!=='string')throw 'search hint';trace+='s';return 'a';}},position={valueOf:function(){trace+='p';needle[Symbol.toPrimitive]=function(){throw 'reread needle';};receiver.toString=function(){throw 'reread receiver';};return method==='endsWith'?3:0;}};
 if(!String.prototype[method].call(receiver,needle,position)||trace!=='rmsp')throw 'ordered once';
 var trace='',needle={get [Symbol.match](){trace+='m';this.toString=function(){trace+='s';return 'a';};return undefined;}};
 if(!'a'[method](needle)||trace!=='ms')throw 'live conversion after match Get';
}
"#); }
#[test]
fn string_predicate_protocol_abrupt_identity_and_no_later_hooks() { check(r#"
for(var method of ['includes','startsWith','endsWith']){
 for(var stage of ['receiver','match','needle','position']){
  var trace='',marker={},receiver={toString:function(){trace+='r';if(stage==='receiver')throw marker;return 'a';}},needle={get [Symbol.match](){trace+='m';if(stage==='match')throw marker;return false;},toString:function(){trace+='s';if(stage==='needle')throw marker;return 'a';}},position={valueOf:function(){trace+='p';throw marker;}},caught=undefined;
  try{String.prototype[method].call(receiver,needle,position);}catch(e){caught=e;}
  var expected=stage==='receiver'?'r':stage==='match'?'rm':stage==='needle'?'rms':'rmsp';if(caught!==marker||trace!==expected)throw 'abrupt stage';
 }
 var later=0,position={valueOf:function(){later++;return 0;}},caught=undefined;try{'a'[method](Symbol(),position);}catch(e){caught=e;}if(!(caught instanceof TypeError)||later)throw 'primitive symbol rejection';
}
"#); }
#[test]
fn string_predicate_protocol_proxy_get_receiver_and_no_target_brand_unwrap() { check(r#"
for(var method of ['includes','startsWith','endsWith']){
 var trace='',target={toString:function(){trace+='s';return 'a';}},p=new Proxy(target,{get:function(t,k,r){if(t!==target||r!==p)throw 'Proxy receiver';if(k===Symbol.match){trace+='m';return undefined;}return Reflect.get(t,k,r);}});
 if(!'a'[method](p)||trace!=='ms')throw 'Proxy ordered Get';
 var target=Object.create(RegExp.prototype),p=new Proxy(target,{get:function(t,k,r){if(k===Symbol.match)return undefined;if(k===Symbol.toPrimitive)return undefined;if(k==='toString')return function(){return 'a';};return Reflect.get(t,k,r);}});
 if(!'a'[method](p))throw 'Proxy prototype lookalike has no RegExp brand';
 var pair=Proxy.revocable({},{});pair.revoke();var called=false,position={valueOf:function(){called=true;return 0;}},caught=undefined;try{'a'[method](pair.proxy,position);}catch(e){caught=e;}if(!(caught instanceof TypeError)||called)throw 'revoked Proxy abrupt';
}
"#); }
#[test]
fn string_predicate_protocol_exact_utf16_capture_reentry_and_positions() { check(r#"
for(var method of ['includes','startsWith','endsWith']){
 var source='a\ud800b',needle={get [Symbol.match](){if(!'x'.includes({toString:function(){return 'x';}}))throw 'match reentry';return false;},toString:function(){return '\ud800';}},position={valueOf:function(){needle.toString=function(){return 'wrong';};if(!'z\udfff'.endsWith({toString:function(){return '\udfff';}}))throw 'position reentry';return method==='endsWith'?2:1;}};
 if(!source[method](needle,position))throw 'raw captured units';
 if(!'😀'[method]({toString:function(){return method==='endsWith'?'\ude00':'\ud83d';}}))throw 'mid-pair units';
 var empty={toString:function(){return '';}};if(!source[method](empty,Infinity)||!source[method](empty,-Infinity))throw 'empty position';
}
"#); }
#[test]
fn string_predicate_protocol_fatal_match_getter_retains_effect_and_recovers() {
    let mut r=Runtime::for_capacity_test();
    r.execute("var published,needle={get [Symbol.match](){published={kept:7};while(true){}}};",&mut NoHost).unwrap();
    let steps=r.limits.steps;r.limits.steps=2048;r.begin_job();
    let error=r.execute("'a'.includes(needle);",&mut NoHost).unwrap_err();assert!(error.contains("2048"),"{error}");clean(&r);
    r.limits.steps=steps;r.begin_job();
    r.execute("if(published.kept!==7||!'a'.includes({toString:function(){return 'a';}}))throw 'fresh object needle';",&mut NoHost).unwrap();clean(&r);
}

#[test]
fn string_predicate_protocol_actual_regexp_proxy_endpoint_guard_stays_explicit() {
    let mut r=Runtime::for_capacity_test();
    let error=r.execute("new Proxy(/a/,{});",&mut NoHost).unwrap_err();
    assert!(error.contains("Proxy")&&error.contains("not implemented"),"{error}");clean(&r);
    r.begin_job();r.execute("if(!'a'.includes({toString:function(){return 'a';}}))throw 'fresh permitted endpoint';",&mut NoHost).unwrap();clean(&r);
}

#[test]
fn string_predicate_protocol_owned_string_exact_fit_budget() {
    for method in ["includes","startsWith","endsWith"] {
        for needle in [Value::String("x".repeat(128)),Value::StringUnits(vec![0xd800;128])] {
            let mut r=Runtime::for_capacity_test();let bytes=needle.bytes();let before=r.value_bytes;
            r.begin_job();r.copy_bytes=5*bytes;
            assert!(matches!(r.string_predicate_value(&Value::String(String::new()),method,&[needle],&mut NoHost).unwrap(),Value::Bool(false)));
            assert_eq!(r.copy_bytes,0);assert_eq!(r.value_bytes,before);clean(&r);
        }
    }
}

#[test]
fn string_predicate_protocol_symbol_type_error_precedes_conversion_budget() {
    for method in ["includes","startsWith","endsWith"] {
        let mut r=Runtime::for_capacity_test();
        let symbol=r.execute("Symbol('needle');",&mut NoHost).unwrap();
        r.begin_job();r.copy_bytes=0;
        let fault=r.string_predicate_value(&Value::String(String::new()),method,&[symbol],&mut NoHost).unwrap_err();
        assert!(fault.exception.is_some()&&fault.message.contains("Symbol"),"{}",fault.message);
        assert!(r.work_attribution.failure_report().is_none());clean(&r);
    }
}

#[test]
fn string_predicate_protocol_bigint_full_conversion_preflight_and_recovery() {
    for method in ["includes","startsWith","endsWith"] {
        let mut r=Runtime::for_capacity_test();let digits="9".repeat(128);
        let needle=Value::BigInt(digits.clone().into());let before=r.value_bytes;
        r.begin_job();r.copy_bytes=2*digits.len()-1;
        let fault=r.string_predicate_value(&Value::String(String::new()),method,&[needle.clone()],&mut NoHost).unwrap_err();
        assert!(fault.exception.is_none());
        let report=r.work_attribution.failure_report().unwrap();
        assert!(report.contains("First rejected: category=conversion-output; requested=128; remaining-before=127."),"{report}");
        assert!(report.contains("conversion-output: bytes=0;"),"{report}");
        assert_eq!(r.value_bytes,before);clean(&r);
        r.begin_job();r.copy_bytes=5*digits.len();
        assert!(matches!(r.string_predicate_value(&Value::String(String::new()),method,&[needle.clone()],&mut NoHost).unwrap(),Value::Bool(false)));
        assert_eq!(r.copy_bytes,0);assert_eq!(r.value_bytes,before);clean(&r);
        r.begin_job();assert!(matches!(r.string_predicate_value(&Value::String(digits),method,&[needle],&mut NoHost).unwrap(),Value::Bool(true)));clean(&r);
    }
}

#[test]
fn string_predicate_protocol_fixed_primitive_exact_fit_budget() {
    for method in ["includes","startsWith","endsWith"] {
        for (needle,bytes) in [(Value::Bool(false),5),(Value::Bool(true),4),(Value::Null,4),(Value::Undefined,9),(Value::Number(12.0),2)] {
            let mut r=Runtime::for_capacity_test();r.begin_job();r.copy_bytes=4*bytes;
            assert!(matches!(r.string_predicate_value(&Value::String(String::new()),method,&[needle],&mut NoHost).unwrap(),Value::Bool(false)));
            assert_eq!(r.copy_bytes,0);clean(&r);
        }
    }
}

#[test]
fn string_predicate_protocol_undefined_match_falls_back_and_primitives_skip_get() { check(r#"
for(var method of ['includes','startsWith','endsWith']){
 var re=/a/;re[Symbol.match]=undefined;var caught=undefined;
 try{'/a/'[method](re);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'undefined brand fallback';
 Object.defineProperty(String.prototype,Symbol.match,{get:function(){throw 'primitive match read';},configurable:true});
 if(!'a'[method]('a'))throw 'primitive needle';delete String.prototype[Symbol.match];
}
"#); }
