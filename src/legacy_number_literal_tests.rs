//! Original legacy numeric grammar, strict-context and recovery witnesses.
use super::*;
struct EvalHost;
impl Host for EvalHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("legacy number native read") }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("legacy number native write") }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("legacy number native call") }
    fn allow_eval(&mut self) -> Result<bool, String> { Ok(true) }
}
fn check(source: &str) {
    let mut runtime = Runtime::for_capacity_test();
    runtime.execute(source, &mut EvalHost).unwrap();
    assert!(runtime.transient_registration_is_empty());
    assert_eq!(runtime.call_depth, 0); assert_eq!(runtime.eval_depth, 0);
}
fn rejects(body: &str) {
    check(&format!("var caught=false;try{{Function({body:?});}}catch(e){{caught=e instanceof SyntaxError;}}if(!caught)throw 'legacy numeric SyntaxError';"));
}
#[test]
fn legacy_number_literal_sloppy_values_fraction_exponent_and_modern_distinctions() {
    check("if(00!==0||077!==63||0010!==8||08!==8||09!==9||078!==78||0009!==9||008.5!==8.5||09e2!==900||08.5e-1!==0.85||08.1_2!==8.12||09e1_2!==9e12||008.0_5!==8.05)throw 'legacy values';");
    check("if(077.toString()!=='63'||08..toString()!=='8'||(077).toString()!=='63')throw 'member access';if(0o77!==63||0x77!==119||0b11!==3||0n!==BigInt(0)||0o77n!==BigInt(63))throw 'modern forms';if(Number('077')!==77||Number('08')!==8||Number('0o77')!==63)throw 'string numeric grammar';");
    check("var o={077:1,08:2};var {077:x,08:y}=o;if(o['63']!==1||o['8']!==2||x!==1||y!==2)throw 'sloppy keys';function f(){return 077;}if(f()!==63)throw 'sloppy function';");
    check("Number.prototype._1n=42;Number.prototype.e1_2n=43;if(077._1n!==42||077.e1_2n!==43)throw 'octal member identifiers';delete Number.prototype._1n;delete Number.prototype.e1_2n;");
    for body in ["077.5;", "077e1;", "00.1;", "00e1;", "077n;", "08n;", "077_7;", "08_0;", "0_8;", "08_1;", "01.2_3;", "077name;", "08name;"] { rejects(body); }
}
#[test]
fn legacy_number_literal_exact_octal_rounding_offsets_and_negative_zero() {
    for integer in [(1u64<<53)+1, (1u64<<53)+3, (1u64<<54)+3, u64::MAX] {
        let text = format!("0{integer:o}"); let mut work = MAX_REGEXP_WORK;
        let tokens = tokenize(&text, &mut work).unwrap();
        let TokenKind::Number(number) = tokens[0].kind else { panic!("numeric token") };
        assert_eq!(number.to_bits(), (integer as f64).to_bits(), "{text}");
        assert_eq!(tokens[0].at(), 0); assert_eq!(tokens[1].at(), text.len());
    }
    check("if(1/(-00)!==-Infinity||1/00!==Infinity)throw 'zero sign';");
}
#[test]
fn legacy_number_literal_strict_script_inheritance_dynamic_and_dormant_bodies() {
    for body in ["'use strict';077;", "'use strict';077._1n;", "'use strict';08;", "'use strict';008.5;", "'use strict';09e2;", "'use strict';08.1_2;", "'use strict';09e1_2;", "function unused(){'use strict';return 077;}", "'use strict';function unused(){return 08;}", "'use strict';({077:1});", "'use strict';var {08:x}={};", "class C{077(){}}", "class C{[077](){}}", "class C extends (077) {}"] { rejects(body); }
    let script = "077;";
    check(&format!("'use strict';var caught=false;try{{eval({script:?});}}catch(e){{caught=e instanceof SyntaxError;}}if(!caught)throw 'strict eval';"));
    let body = "return 077;";
    check(&format!("'use strict';if(Function({body:?})()!==63)throw 'Function has its own strict context';"));
    check("'use strict';if(0o77!==63||0!==0||0.5!==0.5||0e2!==0)throw 'strict modern literals';class C{0o77(){return 1;}}if(new C()[63]()!==1)throw 'strict modern class key';");
}
#[test]
fn legacy_number_literal_strict_early_error_precedes_effect_and_fresh_job_recovers() {
    let mut runtime = Runtime::for_capacity_test();
    runtime.execute("var effect=0;", &mut EvalHost).unwrap();
    for source in ["'use strict';effect=1;077;", "effect=1;function unused(){'use strict';return 08;}", "effect=1;class C{077(){}}"] {
        assert!(runtime.execute(source, &mut EvalHost).is_err());
        assert!(matches!(runtime.execute("effect;", &mut EvalHost).unwrap(), Value::Number(n) if n==0.0));
        assert!(runtime.transient_registration_is_empty());
    }
    runtime.execute("effect=077;", &mut EvalHost).unwrap();
    assert!(matches!(runtime.execute("effect;", &mut EvalHost).unwrap(), Value::Number(n) if n==63.0));
}
#[test]
fn legacy_number_literal_existing_source_token_stop_deadline_and_fresh_scan() {
    let capacity = limits::REGRESSION_CAPACITIES;
    let source = "0".repeat(70_000)+"1;"; let stop=ExecutionInterrupt::new(); stop.cancel();
    for (deadline, interrupt, message) in [(None,Some(&stop),"cancelled"),(Some(Instant::now()-Duration::from_secs(1)),None,"deadline")] {
        let mut work=MAX_REGEXP_WORK;
        let error=tokenize_interruptible(&source,&mut work,capacity,deadline,interrupt).err().unwrap();
        assert!(error.exception.is_none()&&error.message.contains(message),"{}",error.message);
    }
    let mut work=MAX_REGEXP_WORK;let small=limits::Capacities{source_bytes:8,..capacity};
    assert!(tokenize_interruptible(&source,&mut work,small,None,None).err().unwrap().message.contains("source limit"));
    let mut work=MAX_REGEXP_WORK;let small=limits::Capacities{tokens:0,..capacity};
    assert!(tokenize_interruptible("077;",&mut work,small,None,None).err().unwrap().message.contains("token limit"));
    let fresh=ExecutionInterrupt::new();let mut work=MAX_REGEXP_WORK;
    let (tokens,_)=tokenize_interruptible(&source,&mut work,capacity,None,Some(&fresh)).unwrap();
    assert!(matches!(tokens[0].kind,TokenKind::Number(n) if n==1.0));
}
