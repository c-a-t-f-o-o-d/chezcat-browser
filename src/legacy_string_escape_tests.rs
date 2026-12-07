//! Original legacy escape, strict source-context and recovery witnesses.
use super::*;
struct EvalHost;
impl Host for EvalHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("legacy string native read") }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("legacy string native write") }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("legacy string native call") }
    fn allow_eval(&mut self) -> Result<bool, String> { Ok(true) }
}
fn check(source: &str) {
    let mut runtime = Runtime::for_capacity_test();
    runtime.execute(source, &mut EvalHost).unwrap();
    assert!(runtime.transient_registration_is_empty());
    assert_eq!(runtime.call_depth, 0); assert_eq!(runtime.eval_depth, 0);
}
fn rejects(body: &str) {
    check(&format!("var caught=false;try{{Function({body:?});}}catch(e){{caught=e instanceof SyntaxError;}}if(!caught)throw 'legacy string SyntaxError';"));
}
#[test]
fn legacy_string_escape_exact_octal_widths_and_non_octal_digits() {
    for (escape, units) in [
        (r"\0", vec![0]), (r"\00", vec![0]), (r"\000", vec![0]),
        (r"\0000", vec![0,48]), (r"\1", vec![1]), (r"\07", vec![7]),
        (r"\10", vec![8]), (r"\141", vec![97]), (r"\377", vec![255]),
        (r"\400", vec![32,48]), (r"\777", vec![63,55]), (r"\378", vec![31,56]),
        (r"\08", vec![0,56]), (r"\09", vec![0,57]), (r"\8", vec![56]),
        (r"\9", vec![57]), (r"\1234", vec![83,52]),
    ] {
        for quote in ['\'', '"'] {
            let literal = format!("{quote}{escape}{quote}");
            let expected = units.iter().map(u16::to_string).collect::<Vec<_>>().join(",");
            check(&format!("if({literal}!==String.fromCharCode({expected}))throw 'legacy decoded units';"));
        }
    }
    check(r"var s='\ud800\141\udc00';if(s.length!==3||s.charCodeAt(0)!==55296||s.charCodeAt(1)!==97||s.charCodeAt(2)!==56320)throw 'UTF16 neighbors';var o={'\141':7};var {'\141':v}=o;if(v!==7||o.a!==7)throw 'sloppy keys';");
}
#[test]
fn legacy_string_escape_strict_contexts_and_all_property_consumers() {
    for body in [
        r"'use strict';'\1';", r"'use strict';'\8';", r"'use strict';'\09';",
        r"function unused(){'use strict';return '\7';}",
        r"'use strict';function unused(){return '\9';}",
        r"'use strict';({'\141':1});", r"'use strict';var {'\141':x}={};",
        r"class C{'\141'(){}}", r"class C{['\141'](){}}",
        r"'use strict';'\ud800\1';", r"'use strict';({'\ud800\1':1});",
        r"'use strict';var {'\ud800\1':x}={};", r"class C{'\ud800\1'(){}}",
    ] { rejects(body); }
    let script = r"'\1';";
    check(&format!("'use strict';var caught=false;try{{eval({script:?});}}catch(e){{caught=e instanceof SyntaxError;}}if(!caught)throw 'strict eval';"));
    let body = r"return '\141';";
    check(&format!("'use strict';if(Function({body:?})()!=='a')throw 'Function own context';"));
}
#[test]
fn legacy_string_escape_directive_retroactivity_and_lookalikes() {
    for body in [r"'\7';'use strict';", r"'\ud800\7';'use strict';",
        r"function unused(){'\7';'use strict';}",
        r"'plain';'\8';'use strict';'use strict';",
        "'\\9'\n'use strict';"] { rejects(body); }
    check(r"'use\x20strict';if('\141'!=='a')throw 'escaped directive';");
    check(r"('use strict');if('\141'!=='a')throw 'parenthesized directive';");
    check(r"'\1';;'use strict';if('\141'!=='a')throw 'terminated prologue';");
    check(r"'\1';function f(){'use strict';return 'ok';}if(f()!=='ok'||'\141'!=='a')throw 'body boundary';");
}
#[test]
fn legacy_string_escape_strict_raw_and_decoded_backslashes_stay_distinct() {
    check(r"'use strict';if('\\1'!==String.fromCharCode(92,49)||'\u005c1'!==String.fromCharCode(92,49)||'\0\u0031'!==String.fromCharCode(0,49)||'\0'.length!==1||'\x31'!=='1')throw 'strict legal escapes';class C{'\u0061'(){return 7;}}if(new C().a()!==7)throw 'legal class key';");
    check(r"function f(){return '\141';}if(f()!=='a'||f.toString().indexOf('\\141')<0)throw 'original authored source';");
}
#[test]
fn legacy_string_escape_early_errors_precede_effects_and_fresh_jobs_recover() {
    let mut runtime = Runtime::for_capacity_test();
    runtime.execute("var effect=0;", &mut EvalHost).unwrap();
    for source in [r"'use strict';effect=1;'\1';", r"effect=1;function unused(){'\7';'use strict';}", r"effect=1;class C{'\141'(){}}"] {
        assert!(runtime.execute(source, &mut EvalHost).is_err());
        assert!(matches!(runtime.execute("effect;", &mut EvalHost).unwrap(), Value::Number(n) if n==0.0));
        assert!(runtime.transient_registration_is_empty());
    }
    runtime.execute(r"effect='\141';", &mut EvalHost).unwrap();
    assert!(matches!(runtime.execute("effect;", &mut EvalHost).unwrap(), Value::String(s) if s=="a"));
}
#[test]
fn legacy_string_escape_existing_storage_interrupt_deadline_and_recovery() {
    let source = "'".to_owned()+&"a".repeat(70_000)+r"\141';";
    let capacity=limits::REGRESSION_CAPACITIES;
    let stop=ExecutionInterrupt::new();stop.cancel();
    for (deadline,interrupt,message) in [(None,Some(&stop),"cancelled"),(Some(Instant::now()-Duration::from_secs(1)),None,"deadline")] {
        let mut work=MAX_REGEXP_WORK;
        let error=tokenize_interruptible(&source,&mut work,capacity,deadline,interrupt).err().unwrap();
        assert!(error.exception.is_none()&&error.message.contains(message),"{}",error.message);
    }
    let mut work=MAX_REGEXP_WORK;let small=limits::Capacities{string_bytes:1,..capacity};
    assert!(tokenize_interruptible(r"'\141\141'",&mut work,small,None,None).err().unwrap().message.contains("String limit"));
    let fresh=ExecutionInterrupt::new();let mut work=MAX_REGEXP_WORK;
    tokenize_interruptible(&source,&mut work,capacity,None,Some(&fresh)).unwrap();
    check(r"'use strict';if('\u0061'!=='a')throw 'fresh legal escape';");
}

#[test]
fn legacy_string_escape_strict_source_scan_checks_empty_tokens_and_raw_offsets() {
    let stop=ExecutionInterrupt::new();stop.cancel();
    for source in ["''", r"'\1'"] {
        let mut work=MAX_REGEXP_WORK;let tokens=tokenize(source,&mut work).unwrap();
        for (deadline,interrupt,message) in [(None,Some(&stop),"cancelled"),(Some(Instant::now()-Duration::from_secs(1)),None,"deadline")] {
            let error=strict_string_literal_source(source,&tokens[0],deadline,interrupt).err().unwrap();
            assert!(error.exception.is_none()&&error.message.contains(message),"{}",error.message);
        }
    }
    let source="'".to_owned()+&"x".repeat(70_000)+r"\1'";
    let mut work=MAX_REGEXP_WORK;let tokens=tokenize(&source,&mut work).unwrap();
    let error=strict_string_literal_source(&source,&tokens[0],None,None).err().unwrap();
    assert!(matches!(error.exception.as_deref(),Some(Exception::Error("SyntaxError"))));
    let loc=error.location.unwrap();assert_eq!((loc.line,loc.column),(1,70_002));
    let prologue="''\n".repeat(2_000)+"'use strict';";
    let mut work=MAX_REGEXP_WORK;assert!(Parser::parse(&prologue,&mut work).unwrap().strict);
}
