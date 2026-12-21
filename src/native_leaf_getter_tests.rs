//! Audited native leaves retain dispatch guards without redundant input edges.
use super::*;
struct Leaf {
    enabled: bool,
    calls: usize,
}
impl Host for Leaf {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> {
        panic!("no property read")
    }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> {
        panic!("no property write")
    }
    fn call(&mut self, object: u32, method: &str, args: &[Value]) -> Result<Value, String> {
        assert_eq!(object, 900);
        assert_eq!(method, "\0Node.get.firstChild");
        assert!(args.is_empty());
        self.calls += 1;
        Ok(Value::Host(901))
    }
    fn native_leaf_getter(&self, object: u32, method: &str) -> bool {
        self.enabled && object == 900 && method == "\0Node.get.firstChild"
    }
}
fn fixture() -> (Runtime, Value, Leaf) {
    let mut runtime = Runtime::with_limits(limits::BROWSER);
    let function = runtime.host_method(900, "\0Node.get.firstChild").unwrap();
    runtime.begin_job();
    (
        runtime,
        function,
        Leaf {
            enabled: true,
            calls: 0,
        },
    )
}
#[test]
fn native_leaf_getter_needs_no_new_arena_edge_and_restores_call_registration() {
    let (mut runtime, function, mut host) = fixture();
    let before = runtime.root_storage_bytes();
    runtime.limits.heap.retained_values = 0;
    assert!(matches!(
        runtime
            .call_value(function, &[], Value::Host(900), &mut host)
            .unwrap(),
        Value::Host(901)
    ));
    assert_eq!(host.calls, 1);
    assert_eq!(runtime.root_storage_bytes(), before);
    assert!(runtime.transient_registration_is_empty());
}
#[test]
fn native_leaf_getter_opt_out_extra_arguments_and_non_native_receivers_keep_roots() {
    for mode in ["optout", "arguments", "receiver"] {
        let (mut runtime, function, mut host) = fixture();
        let object = Value::Object(runtime.new_object(None).unwrap());
        if mode == "optout" {
            host.enabled = false;
        }
        runtime.limits.heap.retained_values = 0;
        let args = if mode == "arguments" {
            vec![object.clone()]
        } else {
            Vec::new()
        };
        let receiver = if mode == "receiver" {
            object
        } else {
            Value::Host(900)
        };
        let error = runtime
            .call_value(function, &args, receiver, &mut host)
            .unwrap_err();
        assert!(
            error.message.contains("Transient root-reference"),
            "{mode}: {}",
            error.message
        );
        assert_eq!(host.calls, 0);
        assert!(runtime.transient_registration_is_empty());
    }
}
#[test]
fn native_leaf_getter_keeps_receiver_step_and_deadline_guards_and_recovers() {
    for mode in ["receiver", "steps", "deadline"] {
        let (mut runtime, function, mut host) = fixture();
        if mode == "steps" {
            runtime.steps = 0;
        }
        if mode == "deadline" {
            runtime.steps = 256;
            runtime.job_deadline = std::time::Instant::now() - std::time::Duration::from_secs(1);
        }
        let receiver = if mode == "receiver" { 901 } else { 900 };
        let error = runtime
            .call_value(function.clone(), &[], Value::Host(receiver), &mut host)
            .unwrap_err();
        assert!(
            match mode {
                "receiver" => error.message.contains("receiver"),
                "steps" => error.message.contains("step limit"),
                _ => error.message.contains("time limit"),
            },
            "{mode}: {}",
            error.message
        );
        assert_eq!(host.calls, 0);
        assert!(runtime.transient_registration_is_empty());
        runtime.begin_job();
        assert!(matches!(
            runtime
                .call_value(function, &[], Value::Host(900), &mut host)
                .unwrap(),
            Value::Host(901)
        ));
        assert_eq!(host.calls, 1);
        assert!(runtime.transient_registration_is_empty());
    }
}

#[test]
fn argumentless_node_getter_preserves_native_checks_and_effect_order() {
    struct Trace {
        specialized: bool,
        reject: &'static str,
        events: std::cell::RefCell<Vec<&'static str>>,
    }

    impl Host for Trace {
        fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected property read") }
        fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected property write") }
        fn native_leaf_getter(&self, object: u32, method: &str) -> bool {
            self.specialized && object == 900 && method == "\0Node.get.firstChild"
        }
        fn native_access_owner(&self, _: u32) -> Option<u32> { Some(42) }
        fn validate_window_access(&self, caller: Option<u32>, target: u32) -> Result<(), String> {
            self.events.borrow_mut().push("access");
            assert_eq!((caller, target), (None, 42));
            if self.reject == "access" { Err("inaccessible node".into()) } else { Ok(()) }
        }
        fn required_arguments(&self, _: u32, _: &str) -> usize {
            self.events.borrow_mut().push("arity");
            usize::from(self.reject == "arity")
        }
        fn native_operation_caller(&mut self, caller: Option<u32>) {
            assert_eq!(caller, None);
            self.events.get_mut().push("caller");
        }
        fn validate_call(&self, _: u32, _: &str, args: &[Value]) -> Result<(), (&'static str, String)> {
            assert!(args.is_empty());
            self.events.borrow_mut().push("validate");
            if self.reject == "validate" { Err(("TypeError", "invalid getter receiver".into())) } else { Ok(()) }
        }
        fn validate_dictionary_call(
            &mut self, _: u32, _: &str, args: &[Value], fields: Option<&[(&str, Value)]>,
        ) -> Result<(), (&'static str, String)> {
            assert!(args.is_empty() && fields.is_none());
            self.events.get_mut().push("dictionary");
            if self.reject == "dictionary" { Err(("TypeError", "getter dictionary refused".into())) } else { Ok(()) }
        }
        fn prepare_native_microtask(
            &mut self, _: u32, _: &str, args: &[Value], setter: bool,
        ) -> Result<Option<u64>, String> {
            assert!(args.is_empty() && !setter);
            self.events.get_mut().push("reserve");
            Ok(Some(1))
        }
        fn call(&mut self, object: u32, method: &str, args: &[Value]) -> Result<Value, String> {
            assert_eq!((object, method), (900, "\0Node.get.firstChild"));
            assert!(args.is_empty());
            self.events.get_mut().push("getter");
            if self.reject == "getter" { Err("getter failed".into()) } else { Ok(Value::Host(901)) }
        }
        fn begin_pending_blank_frame_load(&mut self) -> Result<Option<usize>, String> {
            self.events.get_mut().push("blank-frame");
            Ok(None)
        }
        fn finish_native_microtask(&mut self, ticket: u64) -> bool {
            assert_eq!(ticket, 1);
            self.events.get_mut().push("finish");
            false
        }
    }

    for reject in ["", "access", "arity", "validate", "dictionary", "getter"] {
        let mut observations = Vec::new();
        for specialized in [false, true] {
            let mut runtime = Runtime::with_limits(limits::BROWSER);
            let function = runtime.host_method(900, "\0Node.get.firstChild").unwrap();
            runtime.begin_job();
            let mut host = Trace { specialized, reject, events: Default::default() };
            let result = runtime.call_value(function, &[], Value::Host(900), &mut host)
                .map(|value| matches!(value, Value::Host(901)))
                .map_err(Fault::display);
            assert_eq!(result.is_ok(), reject.is_empty());
            assert!(runtime.transient_registration_is_empty());
            assert_eq!(runtime.call_depth, 0);
            observations.push((result, host.events.into_inner(), runtime.job_usage()));
        }
        assert_eq!(observations[0], observations[1], "failure stage {reject:?}");
        if reject.is_empty() {
            assert_eq!(observations[1].0, Ok(true));
            assert_eq!(observations[1].1, [
                "access", "arity", "caller", "validate", "caller", "dictionary",
                "reserve", "caller", "getter", "blank-frame", "finish",
            ]);
        }
    }
}
