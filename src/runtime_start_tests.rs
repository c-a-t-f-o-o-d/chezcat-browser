use super::*;

struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { Err("no host".into()) }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { Err("no host".into()) }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { Err("no host".into()) }
}

const PROFILES: [limits::Limits; 3] = [limits::BROWSER, limits::REGRESSION, limits::CAPACITY_REGRESSION];

#[test]
fn a_start_takes_the_time_that_it_needs() {
    for profile in PROFILES {
        // With no seconds at all, every look at the clock is too late.
        let limits = limits::Limits { job_seconds: 0, ..profile };
        let (mut runtime, seen) = Runtime::start(limits, |runtime| {
            runtime.check_execution_time().map_err(Fault::display)?;
            runtime.define_global("made", Value::Number(1.0))?;
            Ok(runtime.functions.len())
        }).unwrap();
        assert!(seen > 0);
        assert_eq!(runtime.limits, limits);
        // The limit holds again for what comes after the start.
        for _ in 0..2 {
            let error = runtime.execute("made", &mut NoHost).unwrap_err();
            assert!(error.contains("Script compilation deadline reached") || error.contains("Execution time limit reached (0 seconds"), "{error}");
            assert_eq!(runtime.check_execution_time().unwrap_err().message, "Execution time limit reached (0 seconds per job).");
            runtime.begin_job();
        }
    }
}

#[test]
fn the_time_of_the_first_script_begins_after_the_start() {
    let before = Instant::now();
    let (runtime, ready) = Runtime::start(limits::REGRESSION, |_| Ok(Instant::now())).unwrap();
    let limit = Duration::from_secs(limits::REGRESSION.job_seconds);
    assert!(ready >= before && runtime.job_deadline >= ready + limit && runtime.job_deadline <= Instant::now() + limit);
}

#[test]
fn a_start_without_room_is_an_error_and_the_next_one_works() {
    for profile in PROFILES {
        for (message, limits) in [
            ("Object identity limit reached (1", limits::Limits { heap: limits::HeapLimits { objects: 1, ..profile.heap }, ..profile }),
            ("Retained value arena storage exhausted", limits::Limits { heap: limits::HeapLimits { retained_values: 64, ..profile.heap }, ..profile }),
            ("Object property limit reached", limits::Limits { heap: limits::HeapLimits { properties: 4, ..profile.heap }, ..profile }),
            ("Binding limit reached (2)", limits::Limits { capacity: limits::Capacities { bindings: 2, ..profile.capacity }, ..profile }),
            ("Execution step limit reached (20", limits::Limits { steps: 20, ..profile }),
            ("copy work limit reached", limits::Limits { copy_bytes: 16, ..profile }),
        ] {
            let error = Runtime::start(limits, |_| Ok(())).err().unwrap_or_else(|| panic!("a start in spite of: {message}"));
            assert!(error.contains(message), "{message}: {error}");
        }
        // The page can fail as a part of the start too.
        assert_eq!(Runtime::start(profile, |_| Err::<(), _>("no page".to_owned())).err().unwrap(), "no page");
        let (mut runtime, ()) = Runtime::start(profile, |_| Ok(())).unwrap();
        assert_eq!(runtime.execute("[1,2].map(function(x){return x+1;}).join()", &mut NoHost).unwrap().to_text(), "2,3");
    }
}
