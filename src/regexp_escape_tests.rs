//! Original literal-output, inverse-decoder and actual matcher witnesses.
use super::*;
use super::super::Host;
use std::time::Instant;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { Err("No native reads".into()) }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { Err("No native writes".into()) }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { Err("No native calls".into()) }
}
fn succeeds(s:&str) { Runtime::for_test().execute(s,&mut NoHost).unwrap(); }
fn escaped(input:&[u16])->Vec<u16> { Escaped::new(input.iter().copied()).collect() }
fn hex(unit:u16)->u16 { match unit { 48..=57=>unit-48,97..=102=>unit-87,_=>panic!("non-lowercase hexadecimal digit") } }
// Independent inverse of the literal escape language; no escape-class
// selection is shared with the producer under test.
fn literal_units(output:&[u16])->Vec<u16> {
    let mut result=Vec::new();let mut at=0;
    while at<output.len() {
        let unit=output[at];at+=1;
        if unit!=92 {result.push(unit);continue;}
        let code=output[at];at+=1;
        let value=match code {
            120|117=>{let count=if code==120{2}else{4};let mut value=0;for _ in 0..count{value=(value<<4)|hex(output[at]);at+=1;}value},
            116=>9,110=>10,118=>11,102=>12,114=>13,
            _=>{assert!("^$\\.*+?()[]{}|/".encode_utf16().any(|u|u==code));code},
        };
        result.push(value);
    }
    result
}

#[test]
fn regexp_escape_exact_leading_syntax_control_punctuation_and_whitespace_vectors() {
    for (input,expected) in [
        ("",""),("foo","\\x66oo"),("0a","\\x30a"),("Z9","\\x5a9"),("_a","_a"),
        ("^$\\.*+?()[]{}|/","\\^\\$\\\\\\.\\*\\+\\?\\(\\)\\[\\]\\{\\}\\|\\/"),
        ("\t\n\u{b}\u{c}\r","\\t\\n\\v\\f\\r"),
        (",-=<>#&!%:;@~'`\"","\\x2c\\x2d\\x3d\\x3c\\x3e\\x23\\x26\\x21\\x25\\x3a\\x3b\\x40\\x7e\\x27\\x60\\x22"),
        (" \u{a0}\u{1680}\u{2000}\u{200a}\u{2028}\u{2029}\u{202f}\u{205f}\u{3000}\u{feff}","\\x20\\xa0\\u1680\\u2000\\u200a\\u2028\\u2029\\u202f\\u205f\\u3000\\ufeff"),
        ("\0\u{85}\u{180e}\u{200b}\u{ffff}😀","\0\u{85}\u{180e}\u{200b}\u{ffff}😀"),
    ] { assert_eq!(escaped(&input.encode_utf16().collect::<Vec<_>>()),expected.encode_utf16().collect::<Vec<_>>(),"{input:?}"); }
    assert_eq!(escaped(&[0xd800,0x41,0xdc00]),"\\ud800A\\udc00".encode_utf16().collect::<Vec<_>>());
}

#[test]
fn regexp_escape_every_utf16_unit_roundtrips_through_independent_literal_decoder() {
    for unit in 0..=u16::MAX {
        for input in [vec![unit],vec![65,unit],vec![unit,90],vec![0xd800,unit,0xdc00]] {
            let output=escaped(&input);
            assert_eq!(literal_units(&output),input,"unit{unit:#06x}");
            assert!(char::decode_utf16(output).all(|c|c.is_ok()),"ill-formed output {unit:#06x}");
        }
    }
}

#[test]
fn regexp_escape_every_supplementary_code_point_keeps_its_pair_unescaped() {
    for lead in 0xd800..=0xdbff { for trail in 0xdc00..=0xdfff {
        let pair=[lead,trail];assert_eq!(escaped(&pair),pair,"{lead:#x} {trail:#x}");
    } }
}

#[test]
fn regexp_escape_metadata_string_only_without_coercion_and_unused_extras() { succeeds(r#"
var f=RegExp.escape,d=Object.getOwnPropertyDescriptor(RegExp,'escape');if(f.name!=='escape'||f.length!==1||!d.writable||d.enumerable||!d.configurable||Object.hasOwn(f,'prototype'))throw 'metadata';
var calls=0,poison={get toString(){calls++;throw 'coercion';},get valueOf(){calls++;throw 'coercion';}};for(var input of [undefined,null,true,1,BigInt(1),Symbol(),poison,new String('a'),new Proxy(poison,{get:function(){calls++;throw 'proxy';}})]){var caught;try{f(input);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'String-only';}if(calls||f.call(null,'a',poison)!=='\\x61'||f('')!=='')throw 'coercion/extras';var caught;try{new f('a');}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'nonconstructor';var saved=f;RegExp.escape=function(){return 'changed';};if(saved('a.b')!=='\\x61\\.b'||RegExp.escape('a')!=='changed')throw 'captured';RegExp.escape=saved;
"#); }

#[test]
fn regexp_escape_actual_matcher_literal_backreference_and_character_class_composition() { succeeds(r#"
for(var text of ['foo','0a','a.b','[a].*','^$','a/b','a-b',' ','\t\n\r','\u2028','\u00a0','😀','\ud800','\udc00','A\ud800B','\ud800\udc00','\u0000','\uffff']){var pattern='^'+RegExp.escape(text)+'$',r=new RegExp(pattern,'u');if(!r.test(text)||r.test(text+'x'))throw 'literal matcher';}
if(!new RegExp('^(a)\\1'+RegExp.escape('2')+'$','u').test('aa2'))throw 'backreference boundary';if(!new RegExp('^[x'+RegExp.escape('-')+']$','u').test('-'))throw 'class hyphen';if(!new RegExp('^'+RegExp.escape('a')+RegExp.escape('.*')+'$','u').test('a.*'))throw 'concatenated pieces';
"#); }

#[test]
fn regexp_escape_raw_units_and_scalar_inputs_share_canonical_wellformed_output() {
    let mut r=Runtime::for_test();
    for input in [vec![0xd800,0xdc00],vec![0xd800,0xd800,0xdc00,0xdc00],vec![0xdc00,0xd800],vec![0x20,0x2029,0xd800]] {
        r.begin_job();let output=r.regexp_escape_value(&Value::StringUnits(input.clone())).unwrap();
        let Value::String(text)=output else {panic!("Escaping must return well-formed canonical text")};
        assert_eq!(literal_units(&text.encode_utf16().collect::<Vec<_>>()),input);
    }
    r.limits.capacity.string_bytes=4;r.begin_job();
    assert!(matches!(r.regexp_escape_value(&Value::StringUnits(vec![0xd83d,0xde00])).unwrap(),Value::String(s) if s=="😀"));
}

#[test]
fn regexp_escape_work_step_deadline_output_and_workspace_refusals_recover() {
    for mode in 0..5 {
        let mut r=Runtime::for_test();let before=r.value_bytes;
        let retained=r.limits.heap.retained_values;let capacity=r.limits.capacity.string_bytes;
        let input=Value::StringUnits(vec![0xd800]);r.begin_job();
        if mode==0 {r.copy_bytes=0;}else if mode==1 {r.steps=0;}else if mode==2 {r.steps=256;r.job_deadline=Instant::now();}else if mode==3 {r.limits.capacity.string_bytes=5;}else {r.limits.heap.retained_values=before+5;}
        let error=r.regexp_escape_value(&input).unwrap_err();assert!(error.exception.is_none(),"{}",error.message);assert_eq!(r.value_bytes,before);assert!(r.transient_registration_is_empty());
        r.limits.capacity.string_bytes=capacity;r.limits.heap.retained_values=retained;r.begin_job();
        assert!(matches!(r.regexp_escape_value(&input).unwrap(),Value::String(s) if s=="\\ud800"));assert_eq!(r.value_bytes,before);
    }
}
