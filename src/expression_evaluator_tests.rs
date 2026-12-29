//! Original heap-evaluation regressions; no captured script execution.
use super::*;

#[derive(Default)]
struct Recorder { records: Vec<String> }
impl Host for Recorder {
    fn allow_eval(&mut self) -> Result<bool, String> { Ok(true) }
    fn get(&mut self, object: u32, property: &str) -> Result<Value, String> {
        if object == 1 && property == "child" { Ok(Value::Host(1)) }
        else { Err("Native read denied in heap-evaluation fixture.".into()) }
    }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> {
        Err("Native write denied in heap-evaluation fixture.".into())
    }
    fn has(&mut self, object: u32, property: &str) -> Result<bool, String> {
        Ok(object == 1 && matches!(property, "record" | "child"))
    }
    fn call(&mut self, object: u32, method: &str, args: &[Value]) -> Result<Value, String> {
        if object == 1 && method == "record" {
            self.records.push(args.first().unwrap_or(&Value::Undefined).to_text());
            Ok(Value::Undefined)
        } else { Err("Native call denied in heap-evaluation fixture.".into()) }
    }
}

fn realm() -> (Runtime, Recorder) {
    let mut runtime = Runtime::for_test();
    runtime.define_global("probe", Value::Host(1)).unwrap();
    (runtime, Recorder::default())
}

fn clean(runtime: &Runtime) {
    assert_eq!((runtime.eval_depth, runtime.call_depth), (0, 0));
    assert_eq!((runtime.evaluation_frames, runtime.evaluation_frame_slots,
                runtime.evaluation_argument_slots), (0, 0, 0));
    assert_eq!(runtime.evaluation_payload_bytes, 0);
}

fn small_stack(action: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .name(std::thread::current().name().unwrap_or("heap-evaluator").to_owned())
        .stack_size(1024 * 1024).spawn(action).unwrap().join().unwrap();
}

fn observation(source: &str, recursive: bool) -> (Result<String, String>, Vec<String>, (usize, usize, usize)) {
    let (mut runtime, mut host) = realm();
    runtime.recursive_evaluation_oracle = recursive;
    runtime.begin_job();
    let result = runtime.execute(source, &mut host).map(|v| v.to_text());
    clean(&runtime);
    (result, host.records, runtime.job_usage())
}

#[test]
fn heap_evaluation_matches_recursive_values_effects_and_work() {
    for source in [
        include_str!("../tools/fixtures/heap-expression-evaluation.js"),
        include_str!("../tools/fixtures/call-evaluation-stack.js"),
        include_str!("../tools/fixtures/parser-continuation-semantics.js"),
        include_str!("../tools/fixtures/primitive-receiver-lookup.js"),
        include_str!("../tools/fixtures/binding-length-reads.js"),
        include_str!("../tools/fixtures/primitive-string-index-reads.js"),
        include_str!("../tools/fixtures/utf16-character-reads.js"),
    ] {
        let expected = observation(source, true);
        assert_eq!(expected.0.as_ref().unwrap(), "ok");
        assert_eq!(observation(source, false), expected, "{source}");
    }
}

#[test]
fn heap_evaluation_matches_recursive_exceptions_and_positions() {
    for source in [
        "var x=0;\n(1+(missingName));",
        "var x=0;\n(null.value)(probe.record('argument'));",
        "var x=0;\n(0)(probe.record('argument'));",
        "var x=0;\nprobe.noSuchMethod(probe.record('argument'));",
        "var x=0;\nvar o={get value(){throw 'marker';}};o.value(1);",
        "var x=0;\nnull[(probe.record('key'),'value')];",
        "var x=0;\nvar o={};o.value||=(probe.record('rhs'),missingName);",
        "var x=0;\n(new (0))(probe.record('argument'));",
        "var x=0;\n(missingName?.value);",
        "var x=0;\n(undefined?.value)(probe.record('argument'));",
        "var x=0;\n({value:0}).value?.(probe.record('argument'));",
        "var x=0;\n(function(a){return a;})(...(null));",
    ] {
        let expected = observation(source, true);
        assert!(expected.0.is_err());
        assert_eq!(observation(source, false), expected, "{source}");
    }
}

#[test]
fn heap_evaluation_thousands_of_calls_fit_one_mib() {
    small_stack(|| {
        for depth in [256, 1024, 2048] {
            let source = format!("function keep(v){{return v;}}{}7{};", "keep(".repeat(depth), ")".repeat(depth));
            let (mut runtime, mut host) = realm();
            assert_eq!(runtime.execute(&source, &mut host).unwrap().to_text(), "7");
            clean(&runtime);
            runtime.begin_job();
            assert_eq!(runtime.execute("keep(9);", &mut host).unwrap().to_text(), "9");
        }
    });
}

#[test]
fn heap_evaluation_thousands_of_members_optional_calls_and_keys_fit_one_mib() {
    small_stack(|| {
        for opening in ["o.keep(", "o['keep'](", "o[s](", "o.keep?.(", "(o?.keep)("] {
            let source = format!(
                "function keep(v){{return v;}}var o={{keep:keep}};var s=Symbol();o[s]=keep;{}7{};",
                opening.repeat(1024), ")".repeat(1024));
            let (mut runtime, mut host) = realm();
            assert_eq!(runtime.execute(&source, &mut host).unwrap().to_text(), "7", "{opening}");
            clean(&runtime);
        }
        let (mut runtime, mut host) = realm();
        assert!(matches!(runtime.execute(&format!("probe{};", ".child".repeat(2048)), &mut host).unwrap(), Value::Host(1)));
        clean(&runtime);
        runtime.begin_job();
        let source = format!("var o={{0:0}};{}0{};", "o[".repeat(2048), "]".repeat(2048));
        assert_eq!(runtime.execute(&source, &mut host).unwrap().to_text(), "0");
        clean(&runtime);
    });
}

// Build a flat arena directly to isolate the execution quota from parsing.
fn binary_program(depth: usize) -> (Rc<Program>, ExprId) {
    let mut program = Parser::parse("1;", &mut MAX_REGEXP_WORK.clone()).unwrap();
    let mut root = 0;
    for _ in 0..depth {
        let id = program.exprs.len();
        program.exprs.push(Expr { kind: ExprKind::Binary("+", root, 0), at: 0, parenthesized: false });
        root = id;
    }
    (Rc::new(program), root)
}

#[test]
fn heap_evaluation_exact_shared_frame_boundary_and_cleanup() {
    small_stack(|| {
        for depth in [MAX_EVALUATION_FRAMES - 1, MAX_EVALUATION_FRAMES] {
            let (program, root) = binary_program(depth);
            let (mut runtime, mut host) = realm();
            runtime.begin_job();
            let result = runtime.eval(&program, root, 0, &Value::Undefined, &mut host);
            if depth < MAX_EVALUATION_FRAMES {
                assert_eq!(result.unwrap().to_number(), MAX_EVALUATION_FRAMES as f64);
            } else {
                assert!(result.err().unwrap().message.contains("Pending evaluation limit reached (4096)"));
            }
            clean(&runtime);
            runtime.begin_job();
            assert_eq!(runtime.execute("2+2;", &mut host).unwrap().to_text(), "4");
        }
    });
}

#[test]
fn browser_heap_evaluation_crosses_the_regression_frame_count_on_one_mib_stack() {
    small_stack(|| {
        let mut runtime = Runtime::new();
        let mut host = Recorder::default();
        let source = format!("1{};", "+1".repeat(10_000));
        assert_eq!(runtime.execute(&source, &mut host).unwrap().to_text(), "10001");
        clean(&runtime);
    });
}

#[test]
fn browser_heap_evaluation_shares_frame_bytes_with_native_roots() {
    let mut runtime = Runtime::new();
    let mut host = Recorder::default();
    let (program, root) = binary_program(1);
    let original_budget = runtime.limits.heap.retained_values;
    runtime.transient_roots.roots.try_reserve_exact(64).unwrap();
    runtime.limits.heap.retained_values = runtime.root_storage_bytes();
    let error = runtime.eval(&program, root, 0, &Value::Undefined, &mut host).unwrap_err();
    assert!(error.message.contains("Evaluation scratch storage limit"));
    clean(&runtime);
    runtime.limits.heap.retained_values = original_budget;
    runtime.begin_job();
    assert_eq!(runtime.eval(&program, root, 0, &Value::Undefined, &mut host).unwrap().to_text(), "2");
    clean(&runtime);
}

#[test]
fn browser_heap_evaluation_charges_live_string_operands_to_scratch() {
    let mut runtime = Runtime::new();
    let mut host = Recorder::default();
    let text = "x".repeat(4096);
    let source = format!("{}''{};", format!("'{text}'+(").repeat(8), ")".repeat(8));
    let program = Rc::new(Parser::parse(&source, &mut MAX_REGEXP_WORK.clone()).unwrap());
    let StmtKind::Expr(root) = program.stmts[program.body[0]].kind else { unreachable!() };
    let original_budget = runtime.limits.heap.retained_values;
    runtime.limits.heap.retained_values = 16 * 1024;
    let error = runtime.eval(&program, root, 0, &Value::Undefined, &mut host).unwrap_err();
    assert!(error.message.contains("Evaluation scratch storage limit"));
    clean(&runtime);
    runtime.limits.heap.retained_values = original_budget;
    runtime.begin_job();
    assert_eq!(runtime.eval(&program, root, 0, &Value::Undefined, &mut host).unwrap().to_text().len(), 8 * 4096);
    clean(&runtime);
}

#[test]
fn heap_evaluation_reentrant_getter_shares_enclosing_frame_quota() {
    let (mut runtime, mut host) = realm();
    runtime.execute("var object={get value(){return 1+2;}};", &mut host).unwrap();
    let program = Rc::new(Parser::parse("object.value;", &mut MAX_REGEXP_WORK.clone()).unwrap());
    let StmtKind::Expr(id) = program.stmts[program.body[0]].kind else { unreachable!() };
    runtime.begin_job();
    runtime.evaluation_frames = MAX_EVALUATION_FRAMES - 2;
    let error = runtime.eval(&program, id, 0, &Value::Undefined, &mut host).err().unwrap();
    assert!(error.message.contains("Pending evaluation limit"), "{}", error.display());
    assert_eq!(runtime.evaluation_frames, MAX_EVALUATION_FRAMES - 2);
    assert_eq!((runtime.eval_depth, runtime.call_depth), (0, 0));
    assert_eq!((runtime.evaluation_frame_slots, runtime.evaluation_argument_slots), (0, 0));
    runtime.evaluation_frames = 0;
    runtime.begin_job();
    assert_eq!(runtime.execute("object.value;", &mut host).unwrap().to_text(), "3");
    clean(&runtime);
}

#[test]
fn heap_evaluation_scratch_capacity_is_shared_and_restored() {
    for (frames, arguments) in [(MAX_EVALUATION_FRAME_SLOTS, 0), (0, MAX_EVALUATION_ARGUMENT_SLOTS)] {
        let (mut runtime, mut host) = realm();
        runtime.execute("function keep(v){return v;}", &mut host).unwrap();
        runtime.begin_job();
        runtime.evaluation_frame_slots = frames;
        runtime.evaluation_argument_slots = arguments;
        // A root leaf needs a logical slot but no continuation/argument buffer.
        assert_eq!(runtime.execute("7;", &mut host).unwrap().to_text(), "7");
        let error = runtime.execute("try{keep(1);}catch(e){probe.record('caught');}finally{probe.record('finally');}", &mut host).unwrap_err();
        assert!(error.contains("Evaluation scratch storage limit"), "{error}");
        assert!(host.records.is_empty());
        assert_eq!((runtime.evaluation_frame_slots, runtime.evaluation_argument_slots), (frames, arguments));
        assert_eq!(runtime.evaluation_frames, 0);
        runtime.evaluation_frame_slots = 0;
        runtime.evaluation_argument_slots = 0;
        runtime.begin_job();
        assert_eq!(runtime.execute("keep(9);", &mut host).unwrap().to_text(), "9");
        clean(&runtime);
    }
}

#[test]
fn heap_evaluation_native_function_recursion_and_reentry_stay_bounded() {
    small_stack(|| {
        for (case, source) in [
            "function recurse(){return recurse();}try{recurse();}catch(e){probe.record('caught');}finally{probe.record('finally');}",
            "var object={get value(){return object.value;}};object.value;",
            "var code='eval(code)';try{eval(code);}catch(e){probe.record('caught');}finally{probe.record('finally');}",
        ].into_iter().enumerate() {
            eprintln!("native reentry case {case}: script recursion, getter recursion, dynamic eval respectively");
            let (mut runtime, mut host) = realm();
            let error = runtime.execute(source, &mut host).unwrap_err();
            assert!(error.contains("limit"), "{error}");
            assert!(host.records.is_empty());
            clean(&runtime);
            runtime.begin_job();
            assert_eq!(runtime.execute("2+2;", &mut host).unwrap().to_text(), "4");
        }
    });
}

#[test]
fn heap_evaluation_native_entry_guard_is_not_the_heap_guard() {
    let (program, root) = binary_program(0);
    let (mut runtime, mut host) = realm();
    runtime.eval_depth = MAX_EVAL_DEPTH;
    let error = runtime.eval(&program, root, 0, &Value::Undefined, &mut host).err().unwrap();
    assert!(error.message.contains("Evaluation nesting limit reached (128)"));
    assert_eq!(runtime.eval_depth, MAX_EVAL_DEPTH);
    assert_eq!(runtime.evaluation_frames, 0);
    runtime.eval_depth = 0;
    clean(&runtime);
}

#[test]
fn heap_evaluation_fatal_work_and_frame_failures_cancel_microtasks() {
    small_stack(|| {
        for (expression, expected) in [
            (format!("1{}", "+1".repeat(MAX_EVALUATION_FRAMES * 2)), "Pending evaluation limit"),
            ("var total=0;for(var i=0;i<2000;i++)total+=payload.charCodeAt(0)".into(), "String/copy work limit"),
        ] {
            let (mut runtime, mut host) = realm();
            runtime.limits.heap.retained_values=64*1024*1024;
            runtime.define_global("payload", Value::String("x".repeat(16 * 1024))).unwrap();
            let source = format!("Promise.resolve().then(function(){{try{{{expression};}}catch(e){{probe.record('caught');}}finally{{probe.record('finally');}}}});Promise.resolve().then(function(){{probe.record('late');}});");
            runtime.execute(&source, &mut host).unwrap();
            let error = runtime.microtask_checkpoint(&mut host).unwrap_err();
            assert!(error.contains(expected), "expected {expected}: {error}");
            assert!(host.records.is_empty());
            assert!(!runtime.has_microtasks());
            clean(&runtime);
            runtime.begin_job();
            assert_eq!(runtime.execute("2+2;", &mut host).unwrap().to_text(), "4");
        }
    });
}

#[test]
fn heap_evaluation_argument_buffers_keep_outer_values_across_nested_calls() {
    let source = concat!(
        "function keep(a,b,c){return a+':'+b+':'+c;}",
        "var answer=keep('outer',keep('middle',...[keep('inner',2,3)],4),'last');",
        "if(answer!=='outer:middle:inner:2:3:4:last')throw answer;",
        "var trace='';var iterator={};iterator[Symbol.iterator]=function(){return {next:function(){trace+='n';throw 'marker';},return:function(){trace+='r';return {};}};};",
        "try{keep(1,...iterator,3);}catch(e){if(e!=='marker')throw e;}",
        "if(trace!=='n')throw trace;'ok';"
    );
    assert_eq!(observation(source, false), observation(source, true));
    assert_eq!(observation(source, false).0.unwrap(), "ok");
}

#[test]
fn heap_evaluation_step_exhaustion_preserves_original_charges() {
    for source in ["1+(2*3);", "null?.method(1);", "(1,2,3);", "true?7:missing;"] {
        let program = Rc::new(Parser::parse(source, &mut MAX_REGEXP_WORK.clone()).unwrap());
        let StmtKind::Expr(id) = program.stmts[program.body[0]].kind else { unreachable!() };
        for steps in 0..24 {
            let mut observations = Vec::new();
            for recursive in [true, false] {
                let (mut runtime, mut host) = realm();
                runtime.recursive_evaluation_oracle = recursive;
                runtime.steps = steps;
                let result = runtime.eval(&program, id, 0, &Value::Undefined, &mut host)
                    .map(|value| value.to_text()).map_err(Fault::display);
                observations.push((result, runtime.steps, host.records));
                clean(&runtime);
            }
            assert_eq!(observations[0], observations[1], "{source}, steps={steps}");
        }
    }
}


#[test]
fn heap_evaluation_original_missing_method_is_catchable_not_a_work_fault() {
    let (mut runtime, mut host) = realm();
    // Use an intentionally absent fixture member: repeat is now implemented.
    // Ordinary missing-method errors remain catchable and preserve later jobs.
    runtime.execute(concat!(
        "Promise.resolve().then(function(){try{'x'.missingFixtureMethod();}",
        "catch(e){probe.record('caught');}finally{probe.record('finally');}});",
        "Promise.resolve().then(function(){probe.record('late');});"
    ), &mut host).unwrap();
    assert!(runtime.microtask_checkpoint(&mut host).unwrap().is_empty());
    assert_eq!(host.records, ["caught", "finally", "late"]);
    assert!(runtime.string_work_failure_report().is_none());
    clean(&runtime);
}

#[test]
fn heap_evaluation_original_repeat_workload_is_fatal_and_recovers_next_job() {
    let (mut runtime, mut host) = realm();
    runtime.execute(concat!(
        "Promise.resolve().then(function(){try{'x'.repeat(100000).repeat(2);}",
        "catch(e){probe.record('caught');}finally{probe.record('finally');}});",
        "Promise.resolve().then(function(){probe.record('late');});"
    ), &mut host).unwrap();
    let error = runtime.microtask_checkpoint(&mut host).unwrap_err();
    assert!(error.contains("Execution step limit reached (250000 per job)"), "{error}");
    assert!(host.records.is_empty());
    clean(&runtime);
    runtime.begin_job();
    runtime.execute("Promise.resolve().then(function(){probe.record('fresh');});", &mut host).unwrap();
    assert!(runtime.microtask_checkpoint(&mut host).unwrap().is_empty());
    assert_eq!(host.records, ["fresh"]);
    clean(&runtime);
}

#[test]
fn heap_evaluation_recursive_calls_keep_finite_success_and_guard_on_one_mib() {
    small_stack(|| {
        let (mut runtime, mut host) = realm();
        runtime.execute("function dive(n){return n?dive(n-1):7;}", &mut host).unwrap();
        runtime.begin_job();
        assert_eq!(runtime.execute("dive(16);", &mut host).unwrap().to_text(), "7");
        clean(&runtime);
        runtime.begin_job();
        let error = runtime.execute("dive(64);", &mut host).unwrap_err();
        assert!(error.contains("limit"), "{error}");
        clean(&runtime);
        runtime.begin_job();
        assert_eq!(runtime.execute("dive(4);", &mut host).unwrap().to_text(), "7");
        clean(&runtime);
    });
}

#[test]
fn heap_evaluation_compound_helpers_match_recursive_semantics_and_charges() {
    for source in [
        "var log='';var item={get value(){log+='v';return 3;}};var a=[item.value,...[4,5]];var o={value:a[0],...{other:a[2]}};log+':'+o.value+':'+o.other;",
        "var input={};input[Symbol.iterator]=function(){var n=0;return {next:function(){return {done:n===2,value:n++};}};};var out=[...input];out.join(':');",
        "var o={get value(){probe.record('getter');return 7;}};`value:${o.value}`;",
        "var key={toString:function(){probe.record('key');return 'x';}};({[key]:(probe.record('value'),2)}).x;",
        "var input={};Object.defineProperty(input,Symbol.iterator,{get:function(){throw 'original';}});[...input];",
    ] {
        assert_eq!(observation(source, false), observation(source, true), "{source}");
    }
}

#[test]
fn heap_evaluation_finite_recursive_array_iterators_fit_one_mib() {
    small_stack(|| {
        for source in [
            "var depth=0,input={};Object.defineProperty(input,Symbol.iterator,{get:function(){if(depth++<12)[...input];depth--;return function(){return [].values();};}});[...input];depth;",
            "var depth=0,input={};input[Symbol.iterator]=function(){var used=false;return {next:function(){if(used)return {done:true};used=true;if(depth<12){depth++;[...input];depth--;}return {done:false,value:1};}};};[...input];depth;",
        ] {
            let (mut runtime, mut host) = realm();
            assert_eq!(runtime.execute(source, &mut host).unwrap().to_text(), "0");
            clean(&runtime);
            runtime.begin_job();
            assert_eq!(runtime.execute("1+2;", &mut host).unwrap().to_text(), "3");
        }
    });
}

#[test]
fn lazy_arguments_preserve_aliases_after_return_and_collection() {
    let (mut runtime, mut host) = realm();
    runtime.execute(r#"
        function pair(x,x) {
            x = 9;
            return () => [arguments[0], arguments[1], x].join(':');
        }
        var first = pair(1), both = pair(1,2);
        function capture(x) {
            return () => { arguments[0] = 4; return x; };
        }
        var write = capture(1);
    "#, &mut host).unwrap();
    runtime.collect_environments();
    let value = runtime.execute("first()+'|'+both()+'|'+write()", &mut host).unwrap();
    assert_eq!(value.to_text(), "1::9|1:9:9|4");
    clean(&runtime);
}

#[test]
fn lazy_arguments_respect_shadowing_defaults_and_unmapped_parameters() {
    let (mut runtime, mut host) = realm();
    let value = runtime.execute(r#"
        function named(arguments) { return arguments; }
        function nested({value: arguments}) { return arguments; }
        function body(x) { let arguments = x + 1; return arguments; }
        function def(x = 1) { x = 7; return arguments[0]; }
        function rest(x, ...tail) { x = 8; return arguments[0]; }
        function strict(x) { 'use strict'; x = 9; return arguments[0]; }
        [named(1), nested({value:2}), body(2), def(4), rest(5), strict(6)].join(':');
    "#, &mut host).unwrap();
    assert_eq!(value.to_text(), "1:2:3:4:5:6");
    clean(&runtime);
}

#[test]
fn nested_leaf_reads_keep_order_locations_and_charges() {
    for source in [
        "function add(x) { return this.y + (x ? x : 0); } add.call({y:3},2)",
        "function T() { this.ok = (new.target === T); } new T().ok",
        "var a=1; a += a + 3; a;",
        "function read(node) { return node.child; } read(probe) === probe;",
        "var count=0; var node={get next(){count++; return this;}}; (node.next === node) && count === 1;",
        "var node=null;\nnode.next;",
        "var x=0;\n1 + (x ? 1 : absentValue);",
        "function read() { return 1 + blocked; let blocked; } read()",
    ] {
        assert_eq!(observation(source, false), observation(source, true), "{source}");
    }
}

#[test]
fn heap_evaluation_member_reference_preserves_receiver_and_side_effects() {
    for source in [
        "var n=0,o={x:1};function key(){n++;return 'x';}o[key()]+=3;[n,o.x].join(',');",
        "var log='',o={get a(){log+='a';return {x:4};}};function rhs(){log+='r';return 2;}o.a.x+=rhs();log;",
        "var o={get a(){throw 17;}};try{o.a.x=5;}catch(e){String(e);}",
        "var o={x:2,inc:function(){return ++this.x;}};o.inc()+o.inc();",
    ] {
        let heap = observation(source, false);
        assert!(heap.0.is_ok(), "{source}: {heap:?}");
        assert_eq!(heap, observation(source, true), "{source}");
    }
}
#[test]
fn loops_and_switch_keep_completion_values_across_break_and_continue() {
    for (source, expected) in [
        ("1; do { 2; break; } while (false);", "2"),
        ("1; do { break; } while (false);", "undefined"),
        ("1; while (true) { 2; break; }", "2"),
        ("1; while (true) { break; }", "undefined"),
        ("var i = 0; 1; while (i < 2) { i++; 3; continue; }", "3"),
        ("var j = 0; 1; do { j++; if (j < 3) { 4; continue; } 5; } while (j < 3);", "5"),
        ("1; for (var k = 0; k < 2; k++) { 6; break; }", "6"),
        ("1; for (var k = 0; k < 2; k++) { if (k) break; 6; }", "undefined"),
        ("1; for (var m = 0; m < 2; m++) { 7; continue; }", "7"),
        ("1; for (var n in { a: 1, b: 2 }) { 8; break; }", "8"),
        ("1; for (var o of [1, 2]) { 9; continue; }", "9"),
        ("1; for (var o of [1, 2]) { if (o === 2) continue; 9; }", "undefined"),
        ("1; switch (1) { case 1: 10; break; case 2: 11; }", "10"),
        ("1; switch (1) { case 1: break; }", "undefined"),
        ("1; switch (2) { case 1: 12; case 2: 13; case 3: 14; break; default: 15; }", "14"),
        ("1; switch (9) { case 1: 12; break; default: 15; }", "15"),
        ("1; outer: for (var p = 0; p < 2; p++) { 16; for (;;) { 17; continue outer; } }", "17"),
        ("1; outer: while (true) { while (true) { 18; break outer; } }", "18"),
        ("1; outer: while (true) { 18; while (true) { break outer; } }", "undefined"),
        ("eval('1; do { 19; break; } while (false);')", "19"),
        ("eval('1; switch (1) { case 1: break; }')", "undefined"),
        ("eval('var q = 0; 1; while (q < 2) { q++; 20; continue; }')", "20"),
    ] {
        let (mut runtime, mut host) = realm();
        assert_eq!(runtime.execute(source, &mut host).unwrap().to_text(), expected, "{source}");
        clean(&runtime);
    }
}
