//! Strict, synchronous evaluation of a single self-contained JavaScript module.
//! The loader owns URL identity and authorization. The parser rejects imports,
//! exports and top-level await before evaluation, including in later statements.

use super::*;

impl Runtime {
    pub(crate) fn execute_owned_module(
        &mut self,
        source: &str,
        filename: Option<&str>,
        host: &mut dyn Host,
    ) -> Result<Value, String> {
        self.execute_owned_source(
            source,
            SourceGoal::Module,
            ClassicErrorVisibility::Report,
            filename,
            host,
        )
    }

    pub(super) fn evaluate_module(
        &mut self,
        program: &Rc<Program>,
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        // A fresh variable environment keeps even nested var declarations
        // local. There is no function invocation, arguments binding or receiver.
        let scope = self.new_environment(self.global_environment, true)?;
        let this = Value::Undefined;
        let result = self
            .publish_statement_inputs(scope, &this, None)
            .and_then(|marker| {
                let completion = self
                    .prepare(program, &program.body, scope, true, host)
                    .and_then(|()| self.statements(program, &program.body, scope, &this, host));
                self.restore_root_marker(marker);
                match completion? {
                    Control::Normal(_) => Ok(Value::Undefined),
                    _ => Err(Fault::new("Unexpected module control completion.")),
                }
            });
        // Captured environments survive for callbacks. Uncaptured ones are
        // immediately reusable on both successful and abrupt completion.
        self.release_environment(scope);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct ModuleHost {
        reports: Vec<(String, u32)>,
    }

    impl Host for ModuleHost {
        fn get(&mut self, _: u32, _: &str) -> Result<Value, String> {
            panic!("unexpected native read")
        }
        fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> {
            panic!("unexpected native write")
        }
        fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> {
            panic!("unexpected native call")
        }
        fn begin_main_script_error(
            &mut self,
            _: &Value,
            _: &str,
            filename: &str,
            line: u32,
            _: u32,
        ) -> Result<Option<usize>, String> {
            self.reports.push((filename.to_owned(), line));
            Ok(None)
        }
    }

    #[test]
    fn module_declarations_are_local_and_callbacks_keep_their_strict_environment() {
        let mut runtime = Runtime::for_capacity_test();
        let mut host = ModuleHost::default();
        runtime
            .execute("var x=7, saved; let outer=40;", &mut host)
            .unwrap();
        let value = runtime
            .execute_owned_module(
                r#"
            if (this !== undefined || typeof arguments !== 'undefined') throw 'receiver';
            var x=outer; { var step=1; } let count=0; const unit=1;
            function next() { if (this !== undefined) throw 'strict'; return x + ++count + unit; }
            saved = () => this === undefined ? next() : 0;
            saved;
        "#,
                None,
                &mut host,
            )
            .unwrap();
        assert!(matches!(value, Value::Undefined));
        runtime.begin_job();
        runtime
            .execute_owned_module(
                "var x=1; const step=2; let count=3; function next(){}",
                None,
                &mut host,
            )
            .unwrap();
        runtime.begin_job();
        runtime
            .execute(
                r#"
            if (x !== 7 || typeof step !== 'undefined' || typeof next !== 'undefined'
                || typeof count !== 'undefined' || typeof unit !== 'undefined') throw 'leak';
            if (saved() !== 42 || saved() !== 43) throw 'closure';
        "#,
                &mut host,
            )
            .unwrap();
        assert!(host.reports.is_empty());
        assert!(runtime.transient_registration_is_empty());
    }

    #[test]
    fn module_rejects_unsupported_graphs_and_early_errors_before_effects() {
        for tail in [
            "import './other.js';",
            "import('./other.js');",
            "import.meta.url;",
            "export {};",
            "await value;",
            "return;",
            "var arguments;",
            "var await;",
            "function f(){} function f(){}",
            "function f(){} { var f; }",
            "function bad(a,a){}",
            "<!-- no script comments",
            "\n--> no script comments",
        ] {
            let mut runtime = Runtime::for_capacity_test();
            let mut host = ModuleHost::default();
            runtime.execute("var effect=0;", &mut host).unwrap();
            let source = format!("effect=1; {tail}");
            assert!(
                runtime.execute_owned_module(&source, None, &mut host).is_err(),
                "{tail}"
            );
            runtime.begin_job();
            runtime
                .execute("if (effect !== 0) throw 'prefix';", &mut host)
                .unwrap();
            assert!(runtime.transient_registration_is_empty());
        }
    }

    #[test]
    fn module_failure_restores_classic_context_and_reports_original_location() {
        let mut runtime = Runtime::for_capacity_test();
        let mut host = ModuleHost::default();
        let url = "https://example.test/mod.js";
        assert!(runtime
            .execute_owned_module("var privateName=1;\nundeclared=2;", Some(url), &mut host)
            .is_err());
        assert_eq!(host.reports, [(url.to_owned(), 2)]);
        assert!(runtime.transient_registration_is_empty());
        assert_eq!(runtime.active_classic_source, None);
        assert!(!runtime.strict);
        runtime.begin_job();
        runtime
            .execute(
                "<!-- script\nvar arguments=3; if(typeof privateName !== 'undefined') throw 'leak';",
                &mut host,
            )
            .unwrap();
    }

    #[test]
    fn module_keeps_source_limits_and_cancellation() {
        let mut runtime = Runtime::for_capacity_test();
        let mut host = ModuleHost::default();
        let oversized = " ".repeat(runtime.limits.capacity.source_bytes + 1);
        let err = runtime
            .execute_owned_module(&oversized, None, &mut host)
            .unwrap_err();
        assert!(err.contains("source limit"), "{err}");
        runtime.begin_job();
        let stop = ExecutionInterrupt::new();
        stop.cancel();
        runtime.set_execution_interrupt(stop);
        let err = runtime
            .execute_owned_module("var x;", None, &mut host)
            .unwrap_err();
        assert!(err.contains("cancelled"), "{err}");
        assert!(runtime.transient_registration_is_empty());
    }
}
