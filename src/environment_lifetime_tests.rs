//! Original single-job scope lifetime tests. These do not run captured scripts.

#[test]
#[ignore = "manual optimized runtime benchmark"]
fn measure_lexical_lookup_and_call_setup() {
    const N: usize = 16_000;
    let expressions = [
        ("loop", "1"),
        ("call_zero", "zero()"),
        ("call_one", "one(1)"),
        ("call_three", "three(1,2,3)"),
        ("property", "row.value"),
        ("local", "val"),
        ("captured", "cap"),
        ("global", "top"),
    ];
    for round in 0..6 {
        for offset in 0..expressions.len() {
            let index = if round % 2 == 0 { offset } else { expressions.len() - 1 - offset };
            let (label, expression) = expressions[index];
            let source = format!(
                "var top=1;\
                 function setup(cap){{\
                   function zero(){{return 1;}}\
                   function one(a){{return a;}}\
                   function three(a,b,c){{return a;}}\
                   return function run(val,n){{\
                     var row={{value:1}}, sum=0;\
                     while(n>0){{sum+=({expression});--n;}}\
                     return sum;\
                   }};\
                 }}\
                 setup(1)(1,{N});"
            );
            let mut runtime = Runtime::for_capacity_test();
            let start = std::time::Instant::now();
            let result = runtime.execute(&source, &mut NoHost).unwrap();
            let ns = start.elapsed().as_nanos() / N as u128;
            assert_eq!(result.to_text(), N.to_string(), "{label}");
            assert_accounting(&runtime);
            println!("runtime-bench {round} {label} {ns}");
        }
    }
    for round in 0..6 {
        let mut runtime = Runtime::for_capacity_test();
        runtime.begin_job();
        let parent = runtime.new_environment(runtime.global_environment, true).unwrap();
        let scope = runtime.new_environment(parent, true).unwrap();
        for (env, prefix) in [(parent, "p"), (scope, "q")] {
            for i in 0..32 {
                runtime.put_binding(env, format!("{prefix}{i:02}"), Some(Value::Number(1.0)), Declaration::Var, false).unwrap();
            }
        }
        for (label, name) in [("scope_lookup", "q17"), ("parent_lookup", "p17"), ("binding_read", "q17"), ("lookup_and_read", "q17")] {
            let start = std::time::Instant::now();
            for _ in 0..N {
                let name = std::hint::black_box(name);
                match label {
                    "binding_read" => { std::hint::black_box(runtime.binding_value(scope, name).unwrap()); }
                    "lookup_and_read" => {
                        let env = runtime.lookup(scope, name).unwrap().unwrap();
                        std::hint::black_box(runtime.binding_value(env, name).unwrap());
                    }
                    _ => { std::hint::black_box(runtime.lookup(scope, name).unwrap().unwrap()); }
                }
            }
            println!("runtime-bench {round} {label} {}", start.elapsed().as_nanos() / N as u128);
        }
        assert_accounting(&runtime);
    }
}
use super::*;

struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { Err("Native read denied.".into()) }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { Err("Native write denied.".into()) }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { Err("Native call denied.".into()) }
    fn allow_eval(&mut self) -> Result<bool, String> { Ok(true) }
}

fn assert_accounting(runtime: &Runtime) {
    assert_eq!(runtime.bindings, runtime.environments.iter().flatten().map(|e| e.bindings.len()).sum::<usize>());
    let free: HashSet<_> = runtime.free_environments.iter().copied().collect();
    assert_eq!(free.len(), runtime.free_environments.len(), "duplicate free slot");
    for (id, env) in runtime.environments.iter().enumerate() {
        assert_eq!(free.contains(&id), env.is_none(), "slot {id}");
        if let Some(env) = env {
            if let Some(parent) = env.parent {
                assert!(runtime.environments[parent].is_some(), "dangling parent for {id}");
            }
        }
    }
}

#[test]
fn borrowed_string_key_preserves_read_admission_and_value() {
    for (name, maximum_name_bytes, missing_receiver) in [
        ("entry", usize::MAX, false),
        ("é", usize::MAX, false),
        ("entry", 4, false),
        ("entry", usize::MAX, true),
    ] {
        for steps in 0..=5 {
            for copy_bytes in 0..=3 * name.len() + 1 {
                let mut observations = Vec::new();
                for borrowed in [false, true] {
                    let mut runtime = Runtime::for_test();
                    let row = runtime.execute("({'entry': 7, 'é': 9});", &mut NoHost).unwrap();
                    let object = if missing_receiver { Value::Null } else { row };
                    let key = Value::String(name.to_owned());
                    runtime.begin_job();
                    runtime.steps = steps;
                    runtime.copy_bytes = copy_bytes;
                    if maximum_name_bytes != usize::MAX {
                        runtime.limits.capacity.property_bytes = maximum_name_bytes;
                    }
                    let result = (|| -> Result<Value, Fault> {
                        if borrowed {
                            return runtime.read_reference(&Reference::ComputedProperty(object, key), &mut NoHost);
                        }
                        runtime.step()?;
                        Runtime::require_property_receiver(&object)?;
                        let copy = runtime.copy_value(&key)?;
                        let PropertyKey::String(property) = runtime.property_key(copy, &mut NoHost)? else {
                            panic!("expected a scalar string property key");
                        };
                        runtime.read_property(&object, &property, &mut NoHost)
                    })();
                    observations.push((
                        result.map(|v| v.to_text()).map_err(Fault::display),
                        runtime.steps,
                        runtime.copy_bytes,
                        runtime.work_attribution.failure_report(),
                    ));
                    assert_accounting(&runtime);
                }
                assert_eq!(observations[0], observations[1], "key {name:?}, steps {steps}, copy bytes {copy_bytes}");
            }
        }
    }
}

#[test]
fn environment_lifetime_long_single_job_reuses_uncaptured_blocks_and_calls() {
    for source in [
        "var n=0;while(n<6000){{let local=n;{const next=local+1;n=next;}}}n;",
        "function bump(a){let b=a+1;{let scratch=a;}return b;}var n=0;while(n<6000)n=bump(n);n;",
        "var n=0;for(let i=0;i<6000;i++){let local=i;n++;}n;",
        "var n=0;for(let item of Array(6000)){let copy=item;n++;}n;",
        "var n=0;while(n<6000){switch(n%2){case 0:let one=1;n+=one;break;default:n++;}}n;",
        "var n=0;for(var i=0;i<6000;i++){try{let v=i;throw 1;}catch(e){n+=e;}}n;",
    ] {
        // The actual browser profile, not a special enlarged fixture profile.
        let mut runtime = Runtime::for_capacity_test();
        assert_eq!(runtime.execute(source, &mut NoHost).unwrap().to_text(), "6000", "{source}");
        assert!(runtime.environments.len() < 16, "unbounded arena growth: {}", runtime.environments.len());
        assert_accounting(&runtime);
        assert_eq!((runtime.call_depth, runtime.eval_depth), (0, 0));
    }
}

#[test]
fn environment_lifetime_original_closures_arguments_and_eval_fixture() {
    let mut runtime = Runtime::for_capacity_test();
    assert_eq!(runtime.execute(include_str!("../tools/fixtures/environment-lifetimes.js"), &mut NoHost).unwrap().to_text(), "ok");
    assert!(runtime.environments.len() < 40);
    assert_accounting(&runtime);
    runtime.begin_job();
    assert_eq!(runtime.execute("saved()+':'+fromEval()+':'+capturedDefault()+':'+closures[2]();", &mut NoHost).unwrap().to_text(), "13:22:6:2");
}

#[test]
fn environment_lifetime_parameter_failures_release_partial_setup() {
    let mut runtime = Runtime::for_capacity_test();
    let source = "function bad(){throw 1;}function f(a=2,b=bad()){return a+b;}var n=0;for(var i=0;i<5000;i++){try{f();}catch(e){n+=e;}}n;";
    assert_eq!(runtime.execute(source, &mut NoHost).unwrap().to_text(), "5000");
    assert!(runtime.environments.len() < 16);
    assert_accounting(&runtime);
}

#[test]
fn environment_lifetime_mapped_arguments_pin_ancestors_until_detached() {
    let mut runtime = Runtime::for_capacity_test();
    runtime.execute("var setter;function save(a){setter=function(v){a=v;};return arguments;}var args=save(5);", &mut NoHost).unwrap();
    runtime.begin_job();
    runtime.execute("for(var i=0;i<6000;i++){let unused=i;}setter(17);", &mut NoHost).unwrap();
    runtime.begin_job();
    assert_eq!(runtime.execute("args[0];", &mut NoHost).unwrap().to_text(), "17");
    runtime.begin_job();
    runtime.execute("Object.defineProperty(args,'0',{value:23,writable:false});setter(29);", &mut NoHost).unwrap();
    runtime.begin_job();
    assert_eq!(runtime.execute("args[0];", &mut NoHost).unwrap().to_text(), "23");
    assert_accounting(&runtime);
}

#[test]
fn environment_lifetime_capture_chain_and_capacity_remain_bounded() {
    let mut runtime = Runtime::for_capacity_test();
    let mut parent = 0;
    for _ in 1..MAX_ENVIRONMENTS {
        parent = runtime.new_environment(parent, false).unwrap();
    }
    runtime.capture_environment(parent);
    for id in (1..MAX_ENVIRONMENTS).rev() { runtime.release_environment(id); }
    assert_eq!(runtime.environments.iter().flatten().count(), MAX_ENVIRONMENTS);
    assert!(runtime.new_environment(0, false).unwrap_err().message.contains("Environment limit"));
    // No actual function/arguments handle was published by this direct fixture.
    runtime.collect_environments();
    assert_eq!(runtime.environments.iter().flatten().count(), 1);
    let reused = runtime.new_environment(0, false).unwrap();
    runtime.release_environment(reused);
    runtime.release_environment(reused); // No duplicate free-list entry.
    assert_accounting(&runtime);
}

#[test]
fn environment_lifetime_fatal_exit_releases_bindings_without_refunding_work() {
    let mut runtime = Runtime::for_test();
    runtime.execute("var caught=false,finished=false;", &mut NoHost).unwrap();
    let bindings = runtime.bindings;
    let bytes = runtime.value_bytes - runtime.retained_arena_bytes();
    runtime.begin_job();
    let error = runtime.execute("try{while(true){let local='temporary';}}catch(e){caught=true;}finally{finished=true;}", &mut NoHost).unwrap_err();
    assert!(error.contains("limit"), "{error}");
    assert!(!error.contains("Environment limit"), "transient environments still accumulated: {error}");
    assert_eq!((runtime.bindings, runtime.value_bytes - runtime.retained_arena_bytes()), (bindings, bytes));
    assert!(runtime.job_usage().0 != 0 || runtime.job_usage().1 != 0);
    assert_accounting(&runtime);
    runtime.begin_job();
    assert_eq!(runtime.execute("!caught&&!finished;", &mut NoHost).unwrap().to_text(), "true");
}

#[test]
fn environment_lifetime_loop_abrupt_completions_preserve_captured_bindings() {
    let mut runtime = Runtime::for_capacity_test();
    let source = "var saved=[],n=0;outer:for(let i=0;i<5;i++){try{switch(i){case 0:let v=10;saved.push(function(){return v;});continue outer;case 1:break;default:let w=i;saved.push(function(){return w;});if(i===3)break outer;}}finally{n++;}}if(n!==4||saved[0]()!==10||saved[1]()!==2||saved[2]()!==3)throw 'completion';'ok';";
    assert_eq!(runtime.execute(source, &mut NoHost).unwrap().to_text(), "ok");
    assert_accounting(&runtime);
}
