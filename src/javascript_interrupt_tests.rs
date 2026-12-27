//! Interruption of an actual worker-owned VM with an independently held Stop handle.
use super::*;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

struct WorkerHost {
    started: Sender<()>,
    resume: Receiver<()>,
}

impl Host for WorkerHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> {
        Ok(Value::Undefined)
    }

    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> {
        Err("Unexpected fixture host write.".into())
    }

    fn call(&mut self, _: u32, method: &str, _: &[Value]) -> Result<Value, String> {
        assert_eq!(method, "checkpoint");
        self.started.send(()).unwrap();
        self.resume.recv_timeout(Duration::from_secs(5)).expect("Controller missed the running job");
        Ok(Value::Undefined)
    }
}

#[test]
fn worker_stop_interrupts_a_running_job_and_a_fresh_generation_recovers() {
    let (started, running) = mpsc::channel();
    let (release, resume) = mpsc::channel();
    let first = ExecutionInterrupt::new();
    let worker_handle = first.clone();
    let worker = thread::spawn(move || {
        let mut vm = Runtime::new();
        let mut host = WorkerHost { started, resume };
        vm.define_global("worker", Value::Host(1)).unwrap();
        vm.set_execution_interrupt(worker_handle);
        vm.begin_job();
        let deadline = vm.execution_deadline();
        let error = vm.execute(
            "var caught=0,finalized=0,tail=0,queued=0,progress=0;
             Promise.resolve().then(function(){queued++;});
             try {
                 for(var i=0;i<100000;i++){
                     if(i===64){progress=64;worker.checkpoint();}
                 }
                 tail++;
             } catch(e){caught++;} finally{finalized++;}",
            &mut host,
        ).unwrap_err();
        assert!(error.contains("Script execution cancelled."), "{error}");
        assert!(Instant::now() < deadline, "The fixture must distinguish Stop from the VM deadline");
        assert_eq!(vm.execution_deadline(), deadline);
        assert!(vm.invocation_failed_fatally());
        // Only the running script ends. What it has queued waits.
        // https://html.spec.whatwg.org/multipage/webappapis.html#killing-scripts
        assert!(vm.has_microtasks());
        assert_eq!(vm.eval_depth, 0);
        assert_eq!(vm.call_depth, 0);

        // A budget reset used by nested startup/event processing cannot revoke Stop.
        vm.begin_job();
        assert!(vm.execute("tail++;", &mut host).unwrap_err().contains("execution cancelled"));
        vm.set_execution_interrupt(ExecutionInterrupt::new());
        vm.begin_job();
        assert_eq!(vm.execute("progress+','+caught+','+finalized+','+tail+','+queued;", &mut host)
            .unwrap().to_text(), "64,0,0,0,0");
        vm.microtask_checkpoint(&mut host).unwrap();
        assert!(!vm.has_microtasks());
        assert_eq!(vm.execute("queued;", &mut host).unwrap().to_text(), "1");
    });
    running.recv_timeout(Duration::from_secs(5)).expect("The actual loop did not reach its checkpoint");
    first.cancel();
    release.send(()).unwrap();
    worker.join().unwrap();
}

#[test]
fn stale_or_foreign_stop_does_not_cancel_another_generation_or_reset_its_budget() {
    let mut vm = Runtime::for_test();
    let old = ExecutionInterrupt::new();
    let active = ExecutionInterrupt::new();
    let (started, _) = mpsc::channel();
    let (_, resume) = mpsc::channel();
    let mut host = WorkerHost { started, resume };
    vm.set_execution_interrupt(old.clone());
    vm.begin_job();
    vm.set_execution_interrupt(active.clone());
    let deadline = vm.execution_deadline();
    let steps = vm.steps;
    old.cancel();
    assert!(!active.is_cancelled());
    assert_eq!(vm.steps, steps);
    assert_eq!(vm.execution_deadline(), deadline);
    assert_eq!(vm.execute("6*7;", &mut host).unwrap().to_text(), "42");

    active.cancel();
    let retained = vm.retained_source;
    let error = vm.compile_handler("return 42;").unwrap_err();
    assert!(error.contains("execution cancelled"), "{error}");
    assert_eq!(vm.retained_source, retained);
    assert!(vm.invocation_failed_fatally());
}

#[test]
fn cancelled_compilation_stops_before_retaining_program_storage() {
    let cancelled = ExecutionInterrupt::new();
    cancelled.cancel();
    let mut regexp_work = limits::REGRESSION.regexp_work;
    let error = Parser::parse_invocation_context(
        "/* a source unit */ function fixture() { return 42; }",
        &mut regexp_work, false, 0, limits::REGRESSION_CAPACITIES, limits::REGRESSION_HEAP,
        Some(Instant::now() + Duration::from_secs(5)), Some(cancelled),
        false, false, false,
    ).err().expect("Cancelled lexer accepted a source unit");
    assert!(error.exception.is_none());
    assert_eq!(error.message, "Script execution cancelled.");
}
