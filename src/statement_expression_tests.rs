//! Original dynamic-compilation/native-stack regressions, no website programs.
use super::*;

struct NoHost;
impl Host for NoHost {
    fn allow_eval(&mut self) -> Result<bool, String> { Ok(true) }
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { Err("unexpected host get".into()) }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { Err("unexpected host set".into()) }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { Err("unexpected host call".into()) }
}

#[test]
fn conditional_storage_exceeds_old_count_and_refunds_reentrant_failure() {
    let mut runtime = Runtime::new();
    let before = runtime.value_bytes - runtime.retained_arena_bytes();
    let source = format!("{}42;", "if(false);else ".repeat(6000));
    assert_eq!(runtime.execute(&source, &mut NoHost).unwrap().to_number(), 42.0);
    assert_eq!(runtime.value_bytes - runtime.retained_arena_bytes(), before);
    let branch = "if(false);else ".repeat(2000);
    runtime.execute(&format!("function inner(){{{branch}return 7;}}function outer(){{{branch}return inner();}}"), &mut NoHost).unwrap();
    let before = runtime.value_bytes - runtime.retained_arena_bytes();
    let limit = runtime.limits.heap.retained_values;
    runtime.limits.heap.retained_values = runtime.value_bytes + 24_000;
    let error = runtime.execute("outer();", &mut NoHost).unwrap_err();
    assert!(error.contains("Retained value"), "{error}");
    assert_eq!(runtime.value_bytes - runtime.retained_arena_bytes(), before);
    assert!(runtime.transient_registration_is_empty());
    runtime.limits.heap.retained_values = limit;
    runtime.begin_job();
    assert_eq!(runtime.execute("outer();", &mut NoHost).unwrap().to_number(), 7.0);
    assert_eq!(runtime.value_bytes - runtime.retained_arena_bytes(), before);
}

#[test]
fn original_selected_if_branch_native_pressure_on_one_mib_stack() {
    std::thread::Builder::new().stack_size(1024 * 1024).spawn(|| {
        let mut unoptimized_pressure = false;
        let mut completions = [0, 0];
        for braced in [false, true] {
            for depth in [16, 17, 18, 20] {
              for disabled in [true, false] {
                let mut runtime = Runtime::new();
                runtime.transient_roots.disable_if_statement_tail = disabled;
                let code = format!("{}42;{}", "if(true){".repeat(5), "}".repeat(5));
                runtime.define_global("code", Value::String(code)).unwrap();
                let branch = if braced { "{return descend(n-1);}" } else { "return descend(n-1);" };
                let source = format!("function descend(n){{if(n>0){branch}return eval(code);}}descend({depth});");
                let result = runtime.execute(&source, &mut NoHost);
                match result {
                    Ok(value) => {
                        assert_eq!(value.to_number(), 42.0);
                        completions[usize::from(!disabled)] += 1;
                    }
                    Err(error) => {
                        let measured = error.contains("Native stack headroom exhausted");
                        let fallback = !cfg!(windows) && error.contains("Parser nesting limit");
                        assert!((disabled || depth > 16) && (measured || fallback),
                            "braced={braced}; calls={depth}; optimized={}: {error}", !disabled);
                        unoptimized_pressure |= disabled;
                    }
                }
                assert_eq!((runtime.eval_depth, runtime.call_depth, runtime.evaluation_frames), (0, 0, 0));
                runtime.begin_job();
                assert_eq!(runtime.execute("6*7;", &mut NoHost).unwrap().to_number(), 42.0);
              }
            }
        }
        assert!(unoptimized_pressure, "the unoptimized path must reach the measured guard");
        assert!(completions[1] >= completions[0], "unoptimized and optimized: {completions:?}");
    }).unwrap().join().unwrap();
}

#[test]
fn selected_if_tail_matches_original_completions_labels_steps_and_fault_locations() {
    for source in [
        "var n=0;outer:if(true)inner:if(true){n=7;break outer;n=99;}if(n!==7)throw 'label';n;",
        "var n=0;outer:if(false)n=99;else inner:if(true){n=11;break outer;}n;",
        "var n=0;while(n<4){if(++n===2)continue;if(n===3)break;}n;",
        "var x=eval('17;if(false)99;');if(x!==undefined)throw 'empty';x;",
        "var x=eval('17;if(true);');if(x!==undefined)throw 'selected empty';x;",
        "function f(){try{if(true)if(false)return 0;else return 23;}finally{if(true);}}f();",
        "var answer=0;try{if(true)if(false);else throw 29;}catch(e){answer=e;}finally{if(false)answer=99;}answer;",
        "var answer=0;if(false);else if(true)try{throw 29;}catch(e){answer=e;}finally{answer++;}answer;",
        "function f(){if(true)try{return 17;}finally{return 29;}return 0;}f();",
        "if(false);else\nif(true)\n missingName();",
    ] {
        for allowance in (0..=120).chain(std::iter::once(10_000)) {
            let mut results = Vec::new();
            for disabled in [true, false] {
                let mut runtime = Runtime::new();
                runtime.transient_roots.disable_if_statement_tail = disabled;
                runtime.steps = allowance;
                let result = runtime.execute(source, &mut NoHost).map(|value| value.to_text());
                results.push((result, runtime.steps));
                assert_eq!((runtime.eval_depth, runtime.call_depth, runtime.evaluation_frames), (0, 0, 0));
                assert!(runtime.transient_registration_is_empty());
            }
            assert_eq!(results[0], results[1], "allowance={allowance}; source={source}");
        }
    }
}

#[test]
fn statement_expression_original_shallow_dynamic_parse_fits_one_mib() {
    std::thread::Builder::new().stack_size(1024 * 1024).spawn(|| {
        let mut runtime = Runtime::new();
        let source = "function descend(n){if(n>0)return descend(n-1);return eval('6*7;');}descend(20);";
        assert_eq!(runtime.execute(source, &mut NoHost).unwrap().to_number(), 42.0);
        assert_eq!((runtime.eval_depth, runtime.call_depth, runtime.evaluation_frames), (0, 0, 0));
        runtime.begin_job();
        let error = runtime.execute("descend(40);", &mut NoHost).unwrap_err();
        assert!(error.contains("Native stack headroom exhausted")
            || error.contains("Function call limit") || error.contains("Evaluation nesting limit"), "{error}");
        assert_eq!((runtime.eval_depth, runtime.call_depth, runtime.evaluation_frames), (0, 0, 0));
        runtime.begin_job();
        assert_eq!(runtime.execute("descend(1);", &mut NoHost).unwrap().to_number(), 42.0);
    }).unwrap().join().unwrap();
}

#[test]
fn selected_if_pending_metadata_has_an_exact_finite_copy_allowance() {
    for (source, slots) in [("if(true)7;", 1), ("if(false);else if(true)7;", 2)] {
        let charge = slots * std::mem::size_of::<StmtId>();
        for allowance in [0, charge - 1, charge] {
            let mut runtime = Runtime::new();
            let program = runtime.register_program(source, false).unwrap();
            runtime.copy_bytes = allowance;
            let deadline = runtime.job_deadline;
            let result = runtime.statements(&program, &program.body, 0, &Value::Undefined, &mut NoHost);
            if allowance < charge {
                assert!(result.err().unwrap().message.contains("String/copy work limit reached"));
                assert_eq!(runtime.copy_bytes, 0);
            } else {
                let Control::Normal(Some(value)) = result.unwrap() else { panic!("normal completion"); };
                assert_eq!(value.to_number(), 7.0);
                assert_eq!(runtime.copy_bytes, 0);
            }
            assert_eq!(runtime.job_deadline, deadline);
            assert!(runtime.transient_registration_is_empty());
            assert_eq!((runtime.eval_depth, runtime.call_depth), (0, 0));
        }
    }
}

#[test]
fn statement_expression_live_stack_and_recursive_parser_share_measured_headroom() {
    std::thread::Builder::new().stack_size(1024 * 1024).spawn(|| {
        let mut first_rejected = None;
        for arrays in [0, 1, 2, 4, 8, 16, 32, 64, 128, 256, 512, 1024, 2048] {
            let mut runtime = Runtime::new();
            let code = format!("{}42{};", "[".repeat(arrays), "]".repeat(arrays));
            runtime.define_global("code", Value::String(code)).unwrap();
            runtime.begin_job();
            let result = runtime.execute("function descend(n){if(n>0)return descend(n-1);return eval(code);}descend(20);", &mut NoHost);
            match result {
                Ok(_) => assert!(first_rejected.is_none(), "recursive parse admission must be monotonic"),
                Err(error) => {
                    let measured = error.contains("Native stack headroom exhausted during parser entry")
                        || error.contains("Native stack headroom exhausted during evaluator entry");
                    let fallback = !cfg!(windows) && error.contains("nesting limit reached");
                    assert!(measured || fallback, "{error}");
                    first_rejected.get_or_insert(arrays);
                }
            }
            assert_eq!((runtime.eval_depth, runtime.call_depth, runtime.evaluation_frames), (0, 0, 0));
            runtime.begin_job();
            assert_eq!(runtime.execute("6*7;", &mut NoHost).unwrap().to_number(), 42.0);
        }
        let first = first_rejected.expect("recursive parser must retain finite rejection");
        assert!(first > 2, "first rejected depth={first}");
        eprintln!("With 20 live recursive calls, first rejected recursive array depth: {first}");
    }).unwrap().join().unwrap();
}

#[test]
fn restricted_jumps_end_at_a_newline_and_for_headers_need_both_separators() {
    for source in ["for (var i=0\ni<1;i++) {}", "for (;false\n) {}", "if (false)\nelse {}"] {
        assert!(Runtime::for_test().execute(source, &mut NoHost).is_err(), "{source}");
    }
    let source = r#"
if (false); else {}
var hits=0, label=0;
label: for(var i=0;i<2;i++){
    for(var j=0;j<2;j++){
        if(j===0)continue
        label;
        hits++;
        break
        label;
    }
    hits+=10;
}
hits;
"#;
    assert_eq!(Runtime::for_test().execute(source, &mut NoHost).unwrap().to_number(), 22.0);
}

#[test]
fn logical_operands_and_conditions_do_not_coerce_objects() {
    Runtime::for_test().execute(r#"
var calls=0;
function fail(){calls++;throw 'coercion';}
var item={valueOf:fail,toString:fail};
if((item&&7)!==7||(item||fail())!==item||(item?item:fail())!==item||calls!==0)throw 'truth test';
"#, &mut NoHost).unwrap();
}

#[test]
fn relational_comparisons_order_utf16_and_stop_at_the_first_abrupt_conversion() {
    Runtime::for_test().execute(r#"
if(NaN<0||NaN>0||NaN<=0||NaN>=0||0<NaN||0>NaN||0<=NaN||0>=NaN)throw 'unordered';
if(!('\uD800\uDC00'<'\uE000')||!('\u03b2'>'\u03b1'))throw 'code units';
var log='',stop={},side;
function operand(name){return {valueOf:function(){log+=name;if(side===name)throw stop;return 1;}};}
var a=operand('a'),b=operand('b');
function check(compare){
    for(var i=0;i<2;i++){
        side=i?'b':'a';log='';
        try{compare();throw 'missing error';}catch(e){if(e!==stop||log!==(i?'ab':'a'))throw 'order';}
    }
}
check(function(){return a<b;});check(function(){return a>b;});
check(function(){return a<=b;});check(function(){return a>=b;});
"#, &mut NoHost).unwrap();
}

#[test]
fn strict_number_equality_and_loose_symbol_equality_keep_distinct_identities() {
    Runtime::for_test().execute(r#"
var s=Symbol('x'),t=Symbol('x');
if(NaN===NaN||!(+0===-0))throw 'number';
if(!(s==s)||s==t||s=='x'||0==s||s==null||false==s)throw 'symbol';
"#, &mut NoHost).unwrap();
}

#[test]
fn lexical_writes_and_reads_after_failed_initialization_stay_in_the_dead_zone() {
    Runtime::for_test().execute(r#"
var write=false,read=false,marker={},later;
try{ x=4; let x; }catch(e){write=e instanceof ReferenceError;}
function fail(){throw marker;}
try{ later=function(){return y;}; let y=fail(); }catch(e){if(e!==marker)throw e;}
try{later();}catch(e){read=e instanceof ReferenceError;}
if(!write||!read)throw 'uninitialized binding';
"#, &mut NoHost).unwrap();
}

#[test]
fn abrupt_loop_conditions_and_updates_stop_execution_and_do_while_honors_jumps() {
    Runtime::for_test().execute(r#"
var error={},log='',n=0;
function fail(){throw error;}
try{while(fail()){log+='body';}}catch(e){if(e!==error)throw e;log+='c';}
try{for(var i=0;i<1;fail()){log+='b';}}catch(e){if(e!==error)throw e;log+='u';}
do{n++;if(n===1)continue;if(n===3)break;log+='d';}while((log+='t')&&n<5);
if(log!=='cbutdt'||n!==3)throw log;
"#, &mut NoHost).unwrap();
}

#[test]
fn for_condition_and_update_closures_capture_their_own_iteration() {
    Runtime::for_test().execute(r#"
var shared=[],tests=[],updates=[];
for(var v=0;v<3;v++)shared.push(function(){return v;});
for(let i=0;tests.push(function(){return i;})&&i<2;updates.push(function(){return i;}),i++){}
if(shared[0]()!==3||shared[1]()!==3||shared[2]()!==3)throw 'shared var';
if(tests.length!==3||tests[0]()!==0||tests[1]()!==1||tests[2]()!==2)throw 'condition';
if(updates.length!==2||updates[0]()!==1||updates[1]()!==2)throw 'update';
"#, &mut NoHost).unwrap();
}

#[test]
fn switch_skips_a_coercively_equal_case() {
    Runtime::for_test().execute(r#"
var log='';
switch(1){case '1':log+='string';break;case 1:log+='number';break;default:log+='default';}
if(log!=='number')throw log;
"#, &mut NoHost).unwrap();
}

#[test]
fn ordinary_arrows_do_not_own_a_prototype() {
    Runtime::for_test().execute(r#"
var arrow=(x)=>x;
if(Object.hasOwn(arrow,'prototype')||Object.getOwnPropertyDescriptor(arrow,'prototype')!==undefined)throw 'prototype';
"#, &mut NoHost).unwrap();
}

#[test]
fn deleting_or_replacing_mapped_arguments_detaches_the_parameter() {
    Runtime::for_test().execute(r#"
function check(a,b){
    var d=Object.getOwnPropertyDescriptor(arguments,'length');
    if(d.value!==2||!d.writable||d.enumerable||!d.configurable)throw 'length';
    a=3;b=4;if(arguments[0]!==3||arguments[1]!==4)throw 'initial mapping';
    if(!delete arguments[0])throw 'delete';
    Object.defineProperty(arguments,'1',{get:function(){return 17;}});
    a=8;b=9;
    if(Object.hasOwn(arguments,'0')||arguments[0]!==undefined||arguments[1]!==17)throw 'detached';
    arguments[0]=21;if(a!==8||b!==9)throw 'remapped';
}
check(1,2);
"#, &mut NoHost).unwrap();
}

#[test]
fn sloppy_receiver_is_boxed_in_the_callee_realm_before_frame_entry() {
    let mut runtime = Runtime::for_capacity_test();
    let realm = runtime.allocate_intrinsic_realm().unwrap();
    let (callee, number) = runtime.with_intrinsic_realm(Some(realm), |r| {
        r.execute("function box(){return this;}", &mut NoHost).map_err(Fault::new)?;
        Ok((r.binding_value(r.global_environment, "box")?, r.binding_value(r.global_environment, "Number")?))
    }).unwrap();
    runtime.transient_roots.script_input_observer = Some(|r, _, _, receiver| {
        assert_eq!(r.call_depth, 0);
        assert!(matches!(receiver, Value::Object(_)));
        assert!(r.active_realm.is_some());
    });
    let boxed = runtime.invoke(callee, &[], Value::Number(37.0), &mut NoHost).unwrap();
    runtime.transient_roots.script_input_observer = None;
    assert!(runtime.active_realm.is_none());
    runtime.define_global("boxed", boxed).unwrap();
    runtime.define_global("OtherNumber", number).unwrap();
    runtime.execute(r#"
if(Object.getPrototypeOf(boxed)!==OtherNumber.prototype||boxed instanceof Number||boxed.valueOf()!==37)throw 'realm';
"#, &mut NoHost).unwrap();
}

#[test]
fn math_random_propagates_host_failure_and_uses_the_current_host_in_both_realms() {
    struct Samples(std::vec::IntoIter<Result<f64, String>>);
    impl Host for Samples {
        fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected read") }
        fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected write") }
        fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected call") }
        fn random(&mut self) -> Result<f64, String> { self.0.next().unwrap() }
    }
    let mut runtime = Runtime::for_test();
    let mut samples = Samples(vec![Ok(0.25), Ok(0.75), Err("entropy unavailable".into())].into_iter());
    let realm = runtime.allocate_intrinsic_realm().unwrap();
    let parent = runtime.execute("Math.random;", &mut samples).unwrap();
    let child = runtime.with_intrinsic_realm(Some(realm), |r| {
        assert_eq!(r.execute("Math.random();", &mut samples).unwrap().to_number(), 0.25);
        r.execute("Math.random;", &mut samples).map_err(Fault::new)
    }).unwrap();
    assert!(!strict_equal(&parent, &child));
    assert_eq!(runtime.execute("Math.random();", &mut samples).unwrap().to_number(), 0.75);
    let error = runtime.execute("Math.random();", &mut samples).unwrap_err();
    assert!(error.contains("entropy unavailable"), "{error}");
    assert!(samples.0.next().is_none());
}
