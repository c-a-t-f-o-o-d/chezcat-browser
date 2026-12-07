//! Original browser Script HTML-comment and unchanged token-boundary witnesses.
use super::*;
struct EvalHost;
impl Host for EvalHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("HTML comment native read") }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("HTML comment native write") }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("HTML comment native call") }
    fn allow_eval(&mut self) -> Result<bool, String> { Ok(true) }
}
fn check(source: &str) {
    let mut runtime = Runtime::for_capacity_test();
    runtime.execute(source, &mut EvalHost).unwrap();
    assert!(runtime.transient_registration_is_empty());
    assert_eq!(runtime.call_depth, 0);
    assert_eq!(runtime.eval_depth, 0);
}
#[test]
fn html_like_comment_open_close_all_line_endings_and_source_offsets() {
    for line in ["\r\n", "\r", "\n", "\u{2028}", "\u{2029}"] {
        for prefix in [format!("<!-- ' /* {{ 😀{line}"), format!("--> ' /* {{ 😀{line}"), format!(" \t/**/ /**/ --> bad{line}"), format!("/*{line}*/ /**/ --> bad{line}")] {
            let source = prefix.clone() + "var value=42;value;";
            let mut work = MAX_REGEXP_WORK;
            let tokens = tokenize(&source, &mut work).unwrap();
            assert_eq!(tokens[0].at(), prefix.len());
            assert!(tokens[0].newline());
            check(&(source + "if(value!==42)throw 'comment value';"));
        }
        check(&format!("var value=1;<!-- same line ignored{line}value+=2;{line} /**/ --> ignored{line}if(value!==3)throw 'open and close';"));
        check(&format!("var value=1;/*{line}*/ /**/ --> ignored{line}if(value!==1)throw 'multiline prefix';"));
    }
    for source in ["<!--", "-->", " /**/ --> 'bad", "<!-- \\nthrow 1;", "--> /* unterminated"] {
        let mut work = MAX_REGEXP_WORK;
        let tokens = tokenize(source, &mut work).unwrap();
        assert_eq!(tokens.len(), 1);
        assert!(matches!(tokens[0].kind, TokenKind::End));
    }
}
#[test]
fn html_like_comment_same_line_close_is_still_decrement_and_comparison() {
    check("var a=2;var value=a-->0;if(value!==true||a!==1)throw 'same line operators';");
    check("var a=2;var value=a/**/-->0;if(value!==true||a!==1)throw 'same line delimited comment';");
    check("var a=2;var value=a\n--> ignored\n>0;if(value!==true||a!==2)throw 'newline close comment';");
    check("var text='<!-- -->';var template=`<!-- -->`;if(text!==template||!/<!-- -->/.test(text))throw 'literal data';");
    check("var a=2;var template=`line\n${a-->0}`;if(template!=='line\\ntrue'||a!==1)throw 'template token is not line prefix';");
}
#[test]
fn html_like_comment_restricted_productions_and_strict_script_dynamic_entries() {
    for line in ["\r\n", "\r", "\n", "\u{2028}", "\u{2029}"] {
        check(&format!("function f(){{return<!-- ignored{line}42;}}if(f()!==undefined)throw 'return newline';var x=1,y=2;x<!-- ignored{line}++y;if(x!==1||y!==3)throw 'postfix newline';"));
        let body = format!("throw<!-- ignored{line}1;");
        check(&format!("var caught=false;try{{Function({body:?});}}catch(e){{caught=e instanceof SyntaxError;}}if(!caught)throw 'throw newline';"));
    }
    check("'use strict';<!-- ignored\nvar a=2;\n--> ignored\nif(a!==2)throw 'strict Script comments';var caught=false;try{missingHTMLBinding=1;}catch(e){caught=e instanceof ReferenceError;}if(!caught)throw 'strict directive preserved';");
    let script = "<!-- ignored\n40+2;\n--> ignored";
    check(&format!("if(eval({script:?})!==42)throw 'eval Script';"));
    let body = "<!-- ignored\nreturn 42;\n--> ignored\n";
    check(&format!("if(Function({body:?})()!==42)throw 'Function body';"));
}
#[test]
fn html_like_comment_early_error_has_no_prefix_effect_and_fresh_entry_recovers() {
    let mut runtime = Runtime::for_capacity_test();
    runtime.execute("var effect=0;", &mut EvalHost).unwrap();
    assert!(runtime.execute("effect=1;<!-- ignored\nlet = ;", &mut EvalHost).is_err());
    assert!(matches!(runtime.execute("effect;", &mut EvalHost).unwrap(), Value::Number(n) if n==0.0));
    runtime.execute("--> fresh\neffect=2;", &mut EvalHost).unwrap();
    assert!(matches!(runtime.execute("effect;", &mut EvalHost).unwrap(), Value::Number(n) if n==2.0));
    assert!(runtime.transient_registration_is_empty());
}
#[test]
fn html_like_comment_existing_source_token_and_job_guards() {
    let capacity = limits::REGRESSION_CAPACITIES;
    let stop = ExecutionInterrupt::new(); stop.cancel();
    for marker in ["<!--", "-->"] {
        let source = marker.to_owned() + &"x".repeat(70_000) + "\n1;";
        for (deadline, interrupt, message) in [(None, Some(&stop), "cancelled"), (Some(Instant::now()-Duration::from_secs(1)), None, "deadline")] {
            let mut work = MAX_REGEXP_WORK;
            let error = tokenize_interruptible(&source, &mut work, capacity, deadline, interrupt).err().unwrap();
            assert!(error.exception.is_none() && error.message.contains(message), "{}", error.message);
        }
        let mut work = MAX_REGEXP_WORK;
        let small = limits::Capacities { source_bytes: 8, ..capacity };
        let error = tokenize_interruptible(&source, &mut work, small, None, None).err().unwrap();
        assert!(error.exception.is_none() && error.message.contains("source limit"));
        let mut work = MAX_REGEXP_WORK;
        let fresh = ExecutionInterrupt::new();
        let (tokens, _) = tokenize_interruptible(&source, &mut work, capacity, None, Some(&fresh)).unwrap();
        assert!(matches!(tokens[0].kind, TokenKind::Number(n) if n==1.0));
    }
    let mut work = MAX_REGEXP_WORK;
    let small = limits::Capacities { tokens: 0, ..capacity };
    let error = tokenize_interruptible("<!-- ignored\n1;", &mut work, small, None, None).err().unwrap();
    assert!(error.exception.is_none() && error.message.contains("token limit"));
}
