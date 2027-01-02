//! Checked persistent/transient roots and conservative Script-entry reclamation.
//! Audited entries may reuse proven dead plain-object slots and candidate functions/environments.
use super::{script_heap::{slot, Marks}, *};

#[cfg(test)]
#[path = "property_key_retention_tests.rs"]
mod property_key_retention_tests;

#[cfg(test)]
#[path = "function_array_tests.rs"]
mod array_seed_tests;

#[cfg(test)]
#[path = "scope_candidate_tests.rs"]
mod scope_candidate_tests;

#[cfg(test)]
#[path = "scope_collection_tests.rs"]
mod scope_collection_tests;
#[cfg(test)]
#[path = "new_target_lifetime_tests.rs"]
mod new_target_lifetime_tests;
#[cfg(test)]
#[path = "base_class_lifetime_tests.rs"]
mod base_class_lifetime_tests;
#[cfg(test)]
#[path = "weak_map_gc_tests.rs"]
mod weak_map_gc_tests;
#[cfg(test)]
#[path = "proxy_object_gc_tests.rs"]
mod proxy_object_gc_tests;

#[cfg(test)]
mod plain_object_retirement_tests {
    use super::*;

    struct NoHost;
    impl Host for NoHost {
        fn allow_eval(&mut self) -> Result<bool, String> { Ok(true) }
        fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected get") }
        fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected set") }
        fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected call") }
    }

    #[test]
    fn actual_array_map_reclaims_iterator_slots_across_callback() {
        let mut runtime = Runtime::new();
        runtime.execute("var input = [37, 38];", &mut NoHost).unwrap();
        let limit = runtime.objects.len() + 48;
        runtime.limits.heap.objects = limit;
        while runtime.objects.len() < limit {
            runtime.new_object(None).unwrap();
        }
        let value = runtime.execute(r#"
            var output = input.map(function (item) {
                for (var i = 0; i < 80; i++) {
                    ({});
                    input.values();
                }
                return item;
            });
            output[0] + output[1];
        "#, &mut NoHost).unwrap();
        assert_eq!(value.to_number(), 75.0);
        assert!(runtime.transient_registration_is_empty());
    }

    #[test]
    fn native_split_reclaims_result_slot_before_dispatch_guard() {
        let mut runtime = Runtime::new();
        let split = runtime.execute("String.prototype.split", &mut NoHost).unwrap();
        let limit = runtime.objects.len() + 8;
        runtime.limits.heap.objects = limit;
        while runtime.objects.len() < limit {
            runtime.new_object(None).unwrap();
        }
        assert!(runtime.free_objects.is_empty());
        let result = runtime.call_value(
            split.clone(), &[Value::String(",".into())],
            Value::String("a,b".into()), &mut NoHost,
        ).unwrap();
        let Value::Object(array) = result else { panic!("split result is not an array") };
        assert_eq!(runtime.objects[array].length, Some(2));
        assert!(runtime.transient_registration_is_empty());

        // With every slot rooted, the same native call must still refuse.
        let mut rooted = Runtime::new();
        let split = rooted.execute("String.prototype.split", &mut NoHost).unwrap();
        let limit = rooted.objects.len() + 8;
        rooted.limits.heap.objects = limit;
        while rooted.objects.len() < limit {
            let id = rooted.new_object(None).unwrap();
            rooted.exported_object_roots.insert(id);
        }
        let error = rooted.call_value(
            split, &[Value::String(",".into())],
            Value::String("a,b".into()), &mut NoHost,
        ).unwrap_err();
        assert!(error.message.contains("Object identity limit reached"));
        assert!(rooted.transient_registration_is_empty());
    }

    #[test]
    fn ordinary_edges_keep_their_object_values_under_the_reduced_step_allowance() {
        let mut runtime = Runtime::new();
        let parent = runtime.new_object(None).unwrap();
        let child = runtime.new_object(None).unwrap();
        runtime.set_property(parent, "child".into(), Value::Object(child)).unwrap();
        let trace = |exported: &[Value], steps| {
            let mut meter = Meter { remaining: Some(steps), deadline: runtime.job_deadline };
            let result = runtime.trace_root_graph_candidate_policy(exported, true, true, false, false, RetirementCandidates::ScopeFunctions, &mut meter);
            (result, steps - meter.remaining.unwrap())
        };
        let (unrooted, base_steps) = trace(&[], 1_000_000);
        let unrooted = unrooted.unwrap();
        assert!(!unrooted.objects[parent] && !unrooted.objects[child]);

        // The exported root, two ordinary visits, and the stored property.
        let steps = base_steps + 1 + 2 * (1 + 16) + 4;
        let (rooted, used) = trace(&[Value::Object(parent)], steps);
        let rooted = rooted.unwrap();
        assert!(rooted.objects[parent] && rooted.objects[child]);
        assert_eq!(used, steps);
        let (refused, used) = trace(&[Value::Object(parent)], steps - 1);
        assert_eq!(refused.err(), Some("Execution step limit reached during reachability."));
        assert_eq!(used, steps - 1);
    }


    #[test]
    fn retained_pressure_bypasses_low_yield_collection_delay() {
        let mut runtime = Runtime::new();
        runtime.execute(
            "var box = {}; box.dead = () => 0; function tick() { return 7; } 0;",
            &mut NoHost,
        ).unwrap();
        while runtime.functions.capacity() < 1024
            || runtime.function_arena.occupied < runtime.functions.capacity() * 4 / 5
        {
            runtime.native_function(Builtin::IsNaN, "fixture").unwrap();
        }
        assert_eq!(runtime.execute("box.dead = null; tick();", &mut NoHost).unwrap().to_number(), 7.0);
        assert_eq!((runtime.function_arena.collections, runtime.function_arena.retired), (1, 1));

        let churn = "for (var i = 0; i < 40; i++) { box.temp = () => 0; box.temp = null; tick(); } 0;";
        runtime.execute(churn, &mut NoHost).unwrap();
        assert_eq!((runtime.function_arena.collections, runtime.function_arena.retired), (1, 1));

        // Cross the retained-pressure threshold with allocations still inside the backoff interval.
        runtime.limits.heap.retained_values = runtime.value_bytes * 5 / 4;
        assert_eq!(runtime.execute("tick();", &mut NoHost).unwrap().to_number(), 7.0);
        assert_eq!((runtime.function_arena.collections, runtime.function_arena.retired), (2, 41));
        assert!(runtime.transient_registration_is_empty());
    }

    #[test]
    fn guarded_evaluator_window_recovers_below_occupied_pressure_threshold() {
        let mut runtime = Runtime::new();
        let limit = runtime.objects.len() + 256;
        runtime.limits.heap.objects = limit;
        let window_start = limit - limit / 8;
        while runtime.objects.len() < window_start {
            let id = runtime.new_object(None).unwrap();
            if runtime.objects.len() <= window_start - 8 {
                runtime.exported_object_roots.insert(id);
            }
        }
        runtime.collect_plain_object_candidates_at_entry().unwrap();
        assert_eq!(runtime.free_objects.len(), 8);
        for _ in 0..5 {
            runtime.new_object(None).unwrap();
        }
        assert_eq!(runtime.free_objects.len(), 3);
        assert!(runtime.objects.len() - runtime.free_objects.len() < window_start);
        // The live entry had already passed its retry threshold; isolate the
        // occupied-slot threshold from low-yield backoff in this small arena.
        runtime.next_object_identity_collection_at = runtime.objects.len() - runtime.free_objects.len();

        // Ordinary optional pressure is below its occupied-slot threshold.
        runtime.collect_plain_object_candidates_at_entry().unwrap();
        assert_eq!(runtime.free_objects.len(), 3);
        runtime.collect_plain_object_candidates_before_guarded_window().unwrap();
        assert_eq!(runtime.free_objects.len(), 8);
        assert_eq!(runtime.execute("1 + 2;", &mut NoHost).unwrap().to_number(), 3.0);
        assert!(runtime.transient_registration_is_empty());
    }

    #[test]
    fn assignment_setter_reclaims_iterator_results_with_window_pressure() {
        let mut runtime = Runtime::new();
        let mut host = NoHost;
        runtime.execute(r#"
            var attempts = 0, seen = 0, target = {}, iterator = [1].values();
            Object.defineProperty(target, "value", {set(v) {
                for (var i = 0; i < attempts; i++) iterator.next();
                seen = v;
            }});
        "#, &mut host).unwrap();
        let limit = runtime.objects.len() * 2 + 256;
        let unrooted = limit / 8 + 16;
        runtime.limits.heap.objects = limit;
        while runtime.objects.len() < limit {
            let id = runtime.new_object(None).unwrap();
            if runtime.objects.len() <= limit - unrooted {
                runtime.exported_object_roots.insert(id);
            }
        }
        runtime.next_object_identity_collection_at = 0;
        runtime.collect_plain_object_candidates_at_entry().unwrap();
        assert!(runtime.free_objects.len() >= unrooted);
        assert!(runtime.objects.len() - runtime.free_objects.len() < limit - limit / 8);
        assert!(runtime.free_objects.len() <= limit / 2);
        // Leave the optional retry closed so the nested hard allocation has
        // to collect through the published setter callback boundary.
        runtime.next_object_identity_collection_at = usize::MAX;
        let source = format!("attempts = {}; target.value = 7; seen;", runtime.free_objects.len() + 8);
        assert_eq!(runtime.execute(&source, &mut host).unwrap().to_number(), 7.0);
        assert!(runtime.transient_registration_is_empty());
    }

    #[test]
    fn for_of_loop_reclaims_before_retaining_iterator_state_at_identity_cap() {
        let mut runtime = Runtime::new();
        runtime.execute("var input = [1, 2]; var answer;", &mut NoHost).unwrap();
        let limit = runtime.objects.len() + 16;
        runtime.limits.heap.objects = limit;
        while runtime.objects.len() < limit {
            runtime.new_object(None).unwrap();
        }

        let value = runtime.execute(
            "for (var item of input) { answer = { value: item }; } answer.value;",
            &mut NoHost,
        ).unwrap();
        assert_eq!(value.to_number(), 2.0);
        assert_eq!(runtime.objects.len(), limit);
        assert!(runtime.transient_registration_is_empty());
    }

    #[test]
    fn nested_for_of_body_reclaims_discarded_objects_with_live_iterators() {
        let mut runtime = Runtime::new();
        runtime.execute(r#"
            var input = [37];
            function descend(n) {
                for (var item of input) {
                    ({}); ({});
                    if (n > 0) return descend(n - 1);
                    return (function () { return item; })();
                }
            }
        "#, &mut NoHost).unwrap();
        let limit = runtime.objects.len() + 48;
        runtime.limits.heap.objects = limit;
        while runtime.objects.len() < limit {
            runtime.new_object(None).unwrap();
        }
        assert_eq!(runtime.execute("descend(20);", &mut NoHost).unwrap().to_number(), 37.0);
        assert_eq!(runtime.objects.len(), limit);
        assert!(runtime.transient_registration_is_empty());
    }

    #[test]
    fn for_of_loop_refills_slots_before_arena_growth_reaches_identity_cap() {
        let mut runtime = Runtime::new();
        runtime.execute("var input = [1,2,3,4,5,6,7,8]; var answer;", &mut NoHost).unwrap();
        let limit = runtime.objects.len() + 32;
        runtime.limits.heap.objects = limit;
        while runtime.objects.len() < limit - 8 {
            runtime.new_object(None).unwrap();
        }

        let value = runtime.execute(
            "for (var item of input) { answer = { value: item }; } answer.value;",
            &mut NoHost,
        ).unwrap();
        assert_eq!(value.to_number(), 8.0);
        assert!(runtime.objects.len() <= limit);
        assert!(runtime.transient_registration_is_empty());
    }

    #[test]
    fn for_of_loop_refills_combined_window_below_old_occupied_trigger() {
        let mut runtime = Runtime::new();
        runtime.execute("var input = []; var answer;", &mut NoHost).unwrap();
        let limit = runtime.objects.len() * 2 + 256;
        let unrooted = limit / 8 + 32;
        runtime.limits.heap.objects = limit;
        while runtime.objects.len() < limit {
            let id = runtime.new_object(None).unwrap();
            if runtime.objects.len() <= limit - unrooted {
                runtime.exported_object_roots.insert(id);
            }
        }
        runtime.next_object_identity_collection_at = 0;
        runtime.collect_plain_object_candidates_at_entry().unwrap();
        let first_free = runtime.free_objects.len();
        assert!(first_free >= unrooted);
        for _ in 0..first_free / 2 {
            let id = runtime.new_object(None).unwrap();
            runtime.exported_object_roots.insert(id);
        }
        let available = runtime.free_objects.len();
        assert!(available > limit / 16 && available <= limit / 2);
        assert!(runtime.objects.len() - available < limit - limit / 16);
        runtime.next_object_identity_collection_at = runtime.objects.len() - available;
        let source = format!("input.length = {}; for (var item of input) {{ answer = {{value: 1}}; }} answer.value;", available + 8);
        assert_eq!(runtime.execute(&source, &mut NoHost).unwrap().to_number(), 1.0);
        assert_eq!(runtime.objects.len(), limit);
        assert!(runtime.transient_registration_is_empty());
    }

    #[test]
    fn for_in_loop_reclaims_between_rooted_key_iterations() {
        let mut runtime = Runtime::new();
        runtime.execute("var input = {}, answer; for (var i = 0; i < 256; i++) input['k' + i] = i;", &mut NoHost).unwrap();
        let limit = runtime.objects.len() * 2 + 256;
        runtime.limits.heap.objects = limit;
        while runtime.objects.len() < limit {
            let id = runtime.new_object(None).unwrap();
            if runtime.objects.len() <= limit - limit / 8 - 32 {
                runtime.exported_object_roots.insert(id);
            }
        }
        runtime.next_object_identity_collection_at = 0;
        runtime.collect_plain_object_candidates_at_entry().unwrap();
        let free = runtime.free_objects.len();
        assert!(free >= limit / 8);
        for _ in 0..free / 2 {
            let id = runtime.new_object(None).unwrap();
            runtime.exported_object_roots.insert(id);
        }
        runtime.next_object_identity_collection_at = runtime.objects.len() - runtime.free_objects.len();
        assert_eq!(runtime.execute("for (var key in input) { answer = {value: 1}; } answer.value;", &mut NoHost).unwrap().to_number(), 1.0);
        assert!(runtime.transient_registration_is_empty());
    }

    #[test]
    fn function_expression_reclaims_before_unpublished_metadata_at_identity_cap() {
        let mut runtime = Runtime::new();
        let limit = runtime.objects.len() + 16;
        runtime.limits.heap.objects = limit;
        while runtime.objects.len() < limit {
            runtime.new_object(None).unwrap();
        }

        let function = runtime.compile_handler("return 42;").unwrap();
        let answer = runtime.invoke(function, &[], Value::Undefined, &mut NoHost).unwrap();
        assert_eq!(answer.to_number(), 42.0);
        assert_eq!(runtime.objects.len(), limit);
        assert!(runtime.transient_registration_is_empty());
    }

    #[test]
    fn constructible_function_reclaims_with_only_one_slot_available() {
        let mut runtime = Runtime::new();
        let limit = runtime.objects.len() + 16;
        runtime.limits.heap.objects = limit;
        while runtime.objects.len() < limit - 1 {
            runtime.new_object(None).unwrap();
        }
        runtime.next_object_identity_collection_at = usize::MAX;
        assert_eq!(runtime.execute("var capacity_fn = function () {}; capacity_fn(); 42;", &mut NoHost).unwrap().to_number(), 42.0);
        assert!(runtime.transient_registration_is_empty());
    }

    #[test]
    fn class_definition_uses_retired_object_slots_at_the_identity_cap() {
        let mut runtime = Runtime::new();
        let limit = runtime.objects.len() + 12;
        runtime.limits.heap.objects = limit;
        while runtime.objects.len() < limit {
            runtime.new_object(None).unwrap();
        }
        runtime.collect_plain_object_candidates_at_entry().unwrap();
        assert_eq!((runtime.objects.len(), runtime.free_objects.len()), (limit, 12));

        let value = runtime.execute("class C { static result() { return 42; } } C.result();", &mut NoHost).unwrap();
        assert_eq!(value.to_number(), 42.0);
        assert_eq!(runtime.objects.len(), limit);
        assert!(runtime.transient_registration_is_empty());
    }

    #[test]
    fn low_yield_object_collection_preserves_hard_identity_demand() {
        let mut runtime = Runtime::new();
        let limit = runtime.objects.len() + 256;
        runtime.limits.heap.objects = limit;
        let dead = runtime.new_object(None).unwrap();
        while runtime.objects.len() < limit - limit / 8 {
            let live = runtime.new_object(None).unwrap();
            runtime.exported_object_roots.insert(live);
        }

        runtime.collect_plain_object_candidates_at_entry().unwrap();
        let reused = runtime.new_object(None).unwrap();
        assert!(reuses_slot(reused, dead));
        let steps = runtime.steps;
        runtime.collect_plain_object_candidates_at_entry().unwrap();
        assert_eq!(runtime.steps, steps);
        assert!(runtime.objects.get(reused).is_some());

        while runtime.objects.len() < limit {
            let live = runtime.new_object(None).unwrap();
            runtime.exported_object_roots.insert(live);
        }
        assert!(reuses_slot(runtime.new_object(None).unwrap(), reused));
        assert_eq!(runtime.objects.len(), limit);
    }

    #[test]
    fn audited_entry_replenishes_reusable_slots_before_an_inhibited_call() {
        let mut runtime = Runtime::new();
        let limit = runtime.objects.len() + 256;
        let first_live = runtime.new_object(None).unwrap();
        runtime.set_property(first_live, "value".into(), Value::Number(42.0)).unwrap();
        runtime.exported_object_roots.insert(first_live);
        runtime.limits.heap.objects = limit;
        let retained = limit - limit / 8 - 4;
        while runtime.objects.len() < limit {
            let id = runtime.new_object(None).unwrap();
            if id < retained {
                runtime.exported_object_roots.insert(id);
            }
        }
        runtime.collect_plain_object_candidates_at_entry().unwrap();
        while runtime.free_objects.len() > 3 {
            runtime.new_object(None).unwrap();
        }
        assert_eq!((runtime.objects.len(), runtime.free_objects.len()), (limit, 3));

        runtime.collect_plain_object_candidates_at_entry().unwrap();
        let marker = runtime.inhibit_transient_collection_for("fixture-native-call");
        let result = (0..24).try_for_each(|_| runtime.new_object(None).map(|_| ()));
        runtime.restore_transient_marker(marker);

        result.unwrap();
        assert_eq!(runtime.objects.len(), limit);
        assert_eq!(runtime.get_property(first_live, "value").unwrap().to_number(), 42.0);
    }

    #[test]
    fn low_yield_sweep_defers_entry_work_but_keeps_hard_allocation_recovery() {
        let mut runtime = Runtime::new();
        let limit = runtime.objects.len() + 256;
        runtime.limits.heap.objects = limit;
        runtime.new_object(None).unwrap();
        runtime.new_object(None).unwrap();
        while runtime.objects.len() < limit {
            let live = runtime.new_object(None).unwrap();
            runtime.exported_object_roots.insert(live);
        }
        runtime.collect_plain_object_candidates_at_entry().unwrap();
        runtime.new_object(None).unwrap();
        assert_eq!(runtime.free_objects.len(), 1);

        let steps = runtime.steps;
        runtime.collect_plain_object_candidates_at_entry().unwrap();
        assert_eq!(runtime.steps, steps);

        runtime.new_object(None).unwrap();
        assert!(runtime.free_objects.is_empty());
        runtime.new_object(None).unwrap();
        assert_eq!(runtime.objects.len(), limit);
    }

    #[test]
    fn audited_entry_reuses_dead_objects_and_preserves_exported_aliases() {
        let mut runtime = Runtime::for_test();
        runtime.limits.heap.objects = runtime.objects.len() + 3;
        let live = runtime.new_object(None).unwrap();
        let dead = runtime.new_object(None).unwrap();
        let alias = runtime.new_object(None).unwrap();
        runtime.set_property(live, "alias".into(), Value::Object(alias)).unwrap();
        runtime.set_property(dead, "payload".into(), Value::String("discard".into())).unwrap();
        runtime.exported_object_roots.insert(live);
        let before = (runtime.properties, runtime.value_bytes);

        runtime.collect_plain_object_candidates_at_entry().unwrap();

        assert!(!runtime.objects[live].retired);
        assert!(!runtime.objects[alias].retired);
        assert!(runtime.objects.get(dead).is_none());
        assert_eq!(runtime.properties, before.0 - 1);
        assert_eq!(runtime.value_bytes, before.1 - "payload".len() - "discard".len());
        let reused = runtime.new_object(None).unwrap();
        assert!(reuses_slot(reused, dead));
        assert_eq!(runtime.objects[reused].properties.len(), 0);
        assert!(matches!(runtime.get_property(live, "alias").unwrap(), Value::Object(id) if id == alias));
    }

    #[test]
    fn native_foreach_callbacks_reclaim_dead_objects_without_losing_live_values() {
        let mut runtime = Runtime::for_test();
        let baseline = runtime.objects.len();
        runtime.limits.heap.objects = baseline + 120;
        let result = runtime.execute(r#"
            function run() {
                var items = Array(400).fill(1);
                var receiver = {value: 17};
                var total = 0;
                items.forEach(function (item) {
                    var temporary = {payload: item};
                    total += temporary.payload + this.value;
                }, receiver);
                return total;
            }
            run();
        "#, &mut NoHost).unwrap();
        assert_eq!(result.to_number(), 400.0 * 18.0);
        assert!(runtime.objects.len() <= runtime.limits.heap.objects);
        assert!(!runtime.free_objects.is_empty() || runtime.objects.len() < baseline + 120);
    }

    #[test]
    fn callback_collection_reuses_arguments_slots_and_preserves_live_mappings() {
        let mut runtime = Runtime::for_test();
        let mut host = NoHost;
        runtime.limits.heap.objects = runtime.objects.len() + 192;
        // Every collection also follows the built-in objects. The budget of
        // the small test profile does not cover that.
        runtime.limits.steps = 500_000;
        runtime.begin_job();
        runtime.execute(r#"
            var total = 0, mapped, unmapped, readMapped;
            function keep(value) {
                mapped = arguments;
                readMapped = function () { return value; };
            }
            function keepStrict(value) {
                'use strict';
                unmapped = arguments;
            }
            function accumulate(value) { total += arguments[0]; }
            function accumulateStrict(value) { 'use strict'; total += arguments[0]; }
            function run() {
                for (var i = 0; i < 384; ++i) {
                    accumulate(1);
                    accumulateStrict(2);
                }
            }
            keep({value: 37});
            keepStrict({value: 29});
            queueMicrotask(run);
            Promise.resolve().then(run);
        "#, &mut host).unwrap();
        let errors = runtime.microtask_checkpoint(&mut host).unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        let result = runtime.execute(r#"
            if (mapped[0] !== readMapped() || mapped[0].value !== 37 || unmapped[0].value !== 29)
                throw 'lost arguments value';
            mapped[0] = {value: 42};
            if (readMapped().value !== 42 || unmapped[0].value !== 29)
                throw 'lost parameter mapping';
            total;
        "#, &mut host).unwrap();
        assert_eq!(result.to_number(), 2304.0);
        assert!(runtime.objects.len() - runtime.free_objects.len() < runtime.limits.heap.objects);
    }

    #[test]
    fn callback_collection_reuses_iterator_slots_and_preserves_live_cursors() {
        let mut runtime = Runtime::for_test();
        let mut host = NoHost;
        runtime.limits.heap.objects = runtime.objects.len() + 192;
        // Every collection also follows the built-in objects. The budget of
        // the small test profile does not cover that.
        runtime.limits.steps = 500_000;
        runtime.begin_job();
        runtime.execute(r#"
            var total = 0;
            var liveArray = [{value: 37}, {value: 42}].values();
            var liveMap = new Map([['a', {value: 29}]]).values();
            var liveText = '\ud800A'[Symbol.iterator]();
            if (liveArray.next().value.value !== 37 || liveText.next().value.charCodeAt(0) !== 55296)
                throw 'initial cursor';
            var sources = new Set([2]);
            function iteration() {
                total += [1].values().next().value;
                total += sources.values().next().value;
                'temporary iterator'[Symbol.iterator]();
            }
            function run() {
                for (var i = 0; i < 384; ++i) iteration();
            }
            queueMicrotask(run);
        "#, &mut host).unwrap();
        let errors = runtime.microtask_checkpoint(&mut host).unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        let result = runtime.execute(r#"
            if (liveArray.next().value.value !== 42 || !liveArray.next().done ||
                liveMap.next().value.value !== 29 || !liveMap.next().done ||
                liveText.next().value !== 'A' || !liveText.next().done)
                throw 'lost cursor, source, or string backing';
            total;
        "#, &mut host).unwrap();
        assert_eq!(result.to_number(), 1152.0);
        assert!(runtime.objects.len() - runtime.free_objects.len() < runtime.limits.heap.objects);
    }

    #[test]
    fn audited_iterator_retirement_refunds_only_unreachable_string_backing() {
        let mut runtime = Runtime::for_test();
        runtime.limits.heap.objects = runtime.objects.len() + 2;
        let live = runtime.new_raw_string_iterator(vec![0xd800, 65]).unwrap();
        runtime.exported_object_roots.insert(live);
        let raw = vec![0xd800; 128];
        let backing = raw.capacity() * std::mem::size_of::<u16>();
        let dead = runtime.new_raw_string_iterator(raw).unwrap();
        let before = runtime.value_bytes;

        runtime.collect_plain_object_candidates_at_entry().unwrap();

        assert_eq!(runtime.value_bytes, before - backing);
        assert!(runtime.objects.get(dead).is_none());
        let reused = runtime.new_object(None).unwrap();
        assert!(reuses_slot(reused, dead) && runtime.objects[reused].iterator.is_none());
        let item = runtime.next_native_iterator(live, &mut NoHost).unwrap();
        assert!(matches!(item, Some(Value::StringUnits(units)) if units == [0xd800]));
    }

    #[test]
    fn pressured_assignment_setter_reclaims_objects_and_preserves_evaluator_roots() {
        let mut runtime = Runtime::for_test();
        let mut host = NoHost;
        let limit = runtime.objects.len() + 256;
        runtime.limits.heap.objects = limit;
        runtime.execute(r#"
            var total = 0;
            var saved;
            function consume(object) { total += object.value; }
            var target = {
                set item(input) {
                    for (var i = 0; i < 384; ++i) consume({value: 1});
                    if (input.value !== 2) throw 'lost setter input';
                    saved = input;
                }
            };
            function verify(earlier, assigned) {
                if (earlier.value !== 37 || assigned !== saved || assigned.value !== 2)
                    throw 'lost suspended assignment roots';
            }
            queueMicrotask(function () {
                verify({value: 37}, target.item = {value: 2});
            });
        "#, &mut host).unwrap();
        while runtime.objects.len() < limit - 12 {
            runtime.new_object(None).unwrap();
        }
        // A previous low-yield pass can delay speculative sweeps. Hard
        // allocation must still recover from the fully audited setter call.
        runtime.next_object_identity_collection_at = limit + 1;
        let errors = runtime.microtask_checkpoint(&mut host).unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        let result = runtime.execute("total;", &mut host).unwrap();
        assert_eq!(result.to_number(), 384.0);
        assert!(runtime.transient_registration_is_empty());
    }

    #[test]
    fn native_filter_species_reclaims_capacity_before_constructing_its_result() {
        let mut runtime = Runtime::for_test();
        let mut host = NoHost;
        runtime.execute(r#"
            var flow = 0;
            var source = [{value: 42}, {value: 7}];
            var receiver = {offset: 3};
            var species = {};
            Object.defineProperty(source, "constructor", {
                get: function () { flow = flow * 10 + 1; return species; }
            });
            Object.defineProperty(species, Symbol.species, {
                get: function () { flow = flow * 10 + 2; return Array; }
            });
            function select(value, index, original) {
                if (this !== receiver || original !== source) throw "wrong callback receiver";
                flow = flow * 10 + index + 3;
                delete original[index];
                return value.value + this.offset > 40;
            }
        "#, &mut host).unwrap();
        let lookup = |runtime: &mut Runtime, name| runtime.binding_value(runtime.global_environment, name).unwrap();
        let source = lookup(&mut runtime, "source");
        let Value::Object(array) = source else { panic!("source array"); };
        let filter = runtime.get_property(array, "filter").unwrap();
        let arguments = [lookup(&mut runtime, "select"), lookup(&mut runtime, "receiver")];
        let value = runtime.get_property(array, "0").unwrap();
        let dead = runtime.new_object(None).unwrap();
        runtime.limits.heap.objects = runtime.objects.len();

        let result = runtime.call_value(filter, &arguments, Value::Object(array), &mut host).unwrap();

        let Value::Object(result) = result else { panic!("filter result") };
        assert!(reuses_slot(result, dead));
        assert_eq!(runtime.get_property(result, "length").unwrap().to_number(), 1.0);
        let returned = runtime.get_property(result, "0").unwrap();
        assert!(matches!((value, returned), (Value::Object(a), Value::Object(b)) if a == b));
        assert_eq!(lookup(&mut runtime, "flow").to_number(), 1234.0);
        assert!(runtime.transient_registration_is_empty());
    }

    #[test]
    fn native_iterator_result_reclaims_a_slot_and_preserves_yielded_getter_value() {
        let mut runtime = Runtime::for_test();
        let mut host = NoHost;
        runtime.execute(r#"
            var payload = {value: 42};
            var source = {length: 1, get 0() {
                var result = payload;
                payload = null;
                return result;
            }};
            var iterator = Array.prototype.values.call(source);
        "#, &mut host).unwrap();
        let iterator = runtime.binding_value(runtime.global_environment, "iterator").unwrap();
        let Value::Object(id) = iterator else { panic!("iterator object"); };
        let next = runtime.get_property(id, "next").unwrap();
        let payload = runtime.binding_value(runtime.global_environment, "payload").unwrap();
        let dead = runtime.new_object(None).unwrap();
        runtime.limits.heap.objects = runtime.objects.len();

        let result = runtime.call_value(next, &[], Value::Object(id), &mut host).unwrap();

        let Value::Object(result) = result else { panic!("iterator result") };
        assert!(reuses_slot(result, dead));
        let value = runtime.get_property(result, "value").unwrap();
        let Value::Object(value) = value else { panic!("getter result"); };
        assert!(matches!(payload, Value::Object(expected) if value == expected));
        assert_eq!(runtime.get_property(value, "value").unwrap().to_number(), 42.0);
        assert!(matches!(runtime.get_property(result, "done").unwrap(), Value::Bool(false)));
        assert!(runtime.transient_registration_is_empty());
    }

    #[test]
    fn native_string_iterator_result_rolls_back_recycled_slot_and_cursor() {
        let mut runtime = Runtime::for_test();
        let mut host = NoHost;
        let id = runtime.new_raw_string_iterator(vec![0xd800]).unwrap();
        let next = runtime.get_property(id, "next").unwrap();
        let dead = runtime.new_object(None).unwrap();
        runtime.limits.heap.objects = runtime.objects.len();
        let limit = runtime.limits.heap.properties;
        let before = (runtime.properties, runtime.value_bytes);
        runtime.limits.heap.properties = runtime.properties + 1;

        let error = runtime.call_value(next.clone(), &[], Value::Object(id), &mut host).unwrap_err();

        let message = error.display();
        assert!(message.contains("Object property limit"), "{message}");
        assert!(runtime.objects.get(dead).is_none());
        assert!(runtime.free_objects.contains(&dead));
        assert_eq!((runtime.properties, runtime.value_bytes), before);
        assert!(runtime.transient_registration_is_empty());

        runtime.limits.heap.properties = limit;
        let result = runtime.call_value(next, &[], Value::Object(id), &mut host).unwrap();
        let Value::Object(result) = result else { panic!("iterator result") };
        assert!(reuses_slot(result, dead));
        let value = runtime.get_property(result, "value").unwrap();
        assert!(matches!(value, Value::StringUnits(units) if units == [0xd800]));
    }

    #[test]
    fn retired_weak_key_does_not_alias_a_reused_object_slot() {
        let mut runtime = Runtime::for_test();
        let baseline = runtime.objects.len();
        runtime.limits.heap.objects = baseline + 130;
        let result = runtime.execute(r#"
            var map = new WeakMap();
            var key = {value: 91};
            map.set(key, key.value);
            key = null;
            Array(400).fill(1).forEach(function () { var trash = {}; });
            var fresh = {};
            map.has(fresh) || map.get(fresh) !== undefined;
        "#, &mut NoHost).unwrap();
        assert_eq!(result.to_text(), "false");
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Edge { Object(usize), Function(usize), Environment(usize) }

impl Edge {
    pub(super) fn value(value: &Value, add: &mut impl FnMut(Edge)) {
        match value { Value::Object(id) => add(Self::Object(*id)), Value::Function(id) => add(Self::Function(*id)), _ => {} }
    }

    pub(super) fn reference(reference: &Reference, add: &mut impl FnMut(Edge)) {
        match reference {
            Reference::Binding(id, _) => add(Self::Environment(*id)),
            Reference::Property(receiver, _) | Reference::UnitsProperty(receiver, _) | Reference::SymbolProperty(receiver, _) => Self::value(receiver, add),
            Reference::ComputedProperty(receiver, key) => { Self::value(receiver, add); Self::value(key, add); }
            Reference::SuperProperty { base, receiver, .. } => {
                if let Some(base) = base { Self::value(&base.value(), add); }
                Self::value(receiver, add);
            }
            Reference::Missing(_) | Reference::Global(_) => {}
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ObjectShape { Retired, Ordinary, Arguments, Iterator, Geometry, Native }

impl ObjectShape {
    /// Whether all references of this kind are followed.
    fn can_be_freed(self) -> bool { matches!(self, Self::Ordinary | Self::Arguments | Self::Iterator | Self::Geometry) }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RetirementCandidates { Default, ScopeFunctions, ObjectSlots }

struct Graph {
    objects: Marks,
    object_shapes: Vec<ObjectShape>,
    functions: Marks,
    occupied_functions: Vec<bool>,
    environments: Marks,
    pending: Vec<Edge>,
    // IDs only, reserved before tracing. Weak payloads never become seed roots.
    weak_collections: Vec<usize>,
    /// With a floor: whether the object in a slot is older. Native code can hold
    /// it, and any function, so none of them is gone for a weak collection.
    older: Vec<bool>,
    invalid: bool,
    origin: &'static str,
    source: Option<Edge>,
}

// Charge ID/slot traversal to the existing step/deadline allowance, without
// copying script payloads or spending/resetting the string-copy allowance.
struct Meter { remaining: Option<usize>, deadline: Instant }
impl Meter {
    fn charge(&mut self, count: usize) -> Result<(), &'static str> {
        let Some(remaining) = &mut self.remaining else { return Ok(()); };
        for _ in 0..count {
            if *remaining == 0 { return Err("Execution step limit reached during reachability."); }
            if *remaining & 255 == 0 && Instant::now() >= self.deadline {
                *remaining = 0;
                return Err("Execution time limit reached during reachability.");
            }
            *remaining -= 1;
        }
        Ok(())
    }
}

impl Graph {
    fn new(runtime: &Runtime) -> Result<Self, &'static str> {
        let scratch = |_| "Unable to allocate bounded reachability scratch.";
        let mut pending = Vec::new();
        pending.try_reserve_exact(runtime.objects.len().saturating_add(runtime.functions.len()).saturating_add(runtime.environments.len()))
            .map_err(|_| "Unable to allocate bounded reachability scratch.")?;
        let mut occupied_functions = Vec::new();
        occupied_functions.try_reserve_exact(runtime.functions.len()).map_err(scratch)?;
        occupied_functions.extend(runtime.functions.iter().map(|function| !matches!(function, Function::Vacant)));
        if runtime.weak_collection_count > runtime.objects.len() { return Err("Invalid weak collection allocation count."); }
        let mut weak_collections = Vec::new();
        let nonempty_weak_collections = runtime.weak_collection_count.min(runtime.collection_entries);
        weak_collections.try_reserve_exact(nonempty_weak_collections).map_err(|_| "Unable to allocate bounded weak collection reachability scratch.")?;
        // The graph is a synchronous snapshot. Reuse the same slot
        // classification when deciding seeds, edges, and retirement.
        let mut object_shapes = Vec::new();
        object_shapes.try_reserve_exact(runtime.objects.len())
            .map_err(|_| "Unable to allocate bounded reachability scratch.")?;
        object_shapes.extend(runtime.objects.iter().map(|object| {
            if object.retired { ObjectShape::Retired }
            else if Runtime::has_plain_storage(object) {
                match (object.arguments.is_some(), object.iterator.is_some()) {
                    (false, false) => ObjectShape::Ordinary,
                    (true, false) => ObjectShape::Arguments,
                    (false, true) => ObjectShape::Iterator,
                    (true, true) => ObjectShape::Native,
                }
            }
            else if Runtime::has_only_geometry(object) { ObjectShape::Geometry }
            else { ObjectShape::Native }
        }));
        Ok(Self { objects: Marks::of_objects(&runtime.objects).map_err(scratch)?, object_shapes, functions: Marks::new(&runtime.functions).map_err(scratch)?, occupied_functions,
            environments: Marks::new(&runtime.environments).map_err(scratch)?, pending, weak_collections, older: Vec::new(), invalid: false, origin: "seed", source: None })
    }

    /// Whether a collection may free this object: it was not reached, and it is
    /// of a kind whose references are all followed.
    fn object_is_dead(&self, id: usize) -> bool {
        !self.objects[id] && self.object_shapes[slot(id)].can_be_freed()
    }

    /// Whether the code of the page or native code around it can use the object.
    fn can_be_held(&self, id: usize) -> bool { self.objects[id] || self.older.get(slot(id)) == Some(&true) }

    fn weak_key_live(&self, key: collections::WeakKey) -> bool {
        match key {
            collections::WeakKey::Object(id) => self.can_be_held(id),
            collections::WeakKey::Function(id) => !self.older.is_empty() || self.functions[id],
            // Native and Symbol identities are not reclaimed by this collector.
            // A missing ES expando is not proof that a native key is dead.
            collections::WeakKey::Host(_) | collections::WeakKey::Symbol(_) => true,
        }
    }

    fn add(&mut self, edge: Edge) {
        if let Edge::Object(id) = edge {
            if self.objects.get(id).is_none() || self.object_shapes[slot(id)] == ObjectShape::Retired {
                if !self.invalid {
                    eprintln!("reachability diagnostic: invalid object id={id}, origin={}, source={:?}", self.origin, self.source);
                }
                self.invalid = true;
                return;
            }
        }
        if let Edge::Function(id) = edge {
            if self.functions.get(id).is_none() || !self.occupied_functions[slot(id)] {
                eprintln!("reachability diagnostic: invalid function id={id}");
                self.invalid = true;
                return;
            }
        }
        let mark = match edge {
            Edge::Object(id) => self.objects.get_mut(id),
            Edge::Function(id) => self.functions.get_mut(id),
            Edge::Environment(id) => self.environments.get_mut(id),
        };
        let Some(mark) = mark else { self.invalid = true; return; };
        if !*mark { *mark = true; self.pending.push(edge); }
    }
}

/// How large the heap has to be before objects are freed between two jobs:
/// twice what the last collection left, or that plus a fixed amount if the
/// heap is small. The work of the collections then stays in proportion to the allocations.
pub(super) struct Growth { objects: usize, bytes: usize }

impl Growth {
    const OBJECTS: usize = 16_384;
    const BYTES: usize = 16 * 1024 * 1024;

    fn after(objects: usize, bytes: usize) -> Self {
        Self { objects: objects.saturating_add(objects.max(Self::OBJECTS)), bytes: bytes.saturating_add(bytes.max(Self::BYTES)) }
    }
}

impl Default for Growth { fn default() -> Self { Self::after(0, 0) } }

impl Runtime {
    /// Free the objects that the page dropped, if the heap has grown enough. A
    /// host calls this between two jobs of a document: no script and no native
    /// helper runs, so nothing but the registered roots can hold an object.
    /// The page does not pay for it with the steps of its next job.
    pub(crate) fn collect_dropped_objects_between_jobs(&mut self) {
        let occupied = self.objects.len() - self.free_objects.len();
        if occupied < self.collect_between_jobs.objects && self.value_bytes < self.collect_between_jobs.bytes { return; }
        if self.call_depth != 0 || self.eval_depth != 0 || !self.active_array_joins.is_empty()
            || !self.promises.reachability_is_inactive() || !self.transient_registration_is_empty() { return; }
        let steps = std::mem::replace(&mut self.steps, usize::MAX / 4);
        // A collection that does not finish leaves the heap as it is. The next
        // one waits for more growth.
        let _ = self.collect_plain_object_candidates_for_slots(usize::MAX);
        self.steps = steps;
        self.collect_between_jobs = Growth::after(self.objects.len() - self.free_objects.len(), self.value_bytes);
    }

    fn prepare_weak_collection_sweep(&self, graph: &Graph, meter: &mut Meter) -> Result<(usize, usize), Fault> {
        let mut entries = 0usize;
        let mut bytes = 0usize;
        // Prepay both immutable planning and the later no-fail retain pass.
        meter.charge(graph.weak_collections.len().saturating_mul(2)).map_err(Fault::new)?;
        for &id in &graph.weak_collections {
            let data = self.objects[id].collection.as_ref().unwrap();
            meter.charge(data.weak_slot_count().saturating_mul(4)).map_err(Fault::new)?;
            let (removed, refund) = data.weak_removal_totals(&|key| !graph.can_be_held(id) || !graph.weak_key_live(key));
            entries = entries.checked_add(removed).ok_or_else(|| Fault::new("Invalid weak collection retirement accounting."))?;
            bytes = bytes.checked_add(refund).ok_or_else(|| Fault::new("Invalid weak collection retirement accounting."))?;
        }
        if entries > self.collection_entries || bytes > self.value_bytes {
            return Err(Fault::new("Weak collection refunds exceed retained payload accounting."));
        }
        Ok((entries, bytes))
    }

    fn commit_weak_collection_sweep(&mut self, graph: &Graph, refund: (usize, usize)) {
        // All scans, refunds, deadlines and subsequent arena reservations have
        // been checked. Removing entries neither calls authors nor allocates.
        for &id in &graph.weak_collections {
            self.objects[id].collection.as_mut().unwrap()
                .remove_weak_entries(&|key| !graph.can_be_held(id) || !graph.weak_key_live(key));
        }
        self.collection_entries -= refund.0;
        self.value_bytes -= refund.1;
    }

    pub(super) fn scope_retirement_enabled(&self) -> bool {
        #[cfg(test)]
        { !self.function_arena.disable_scope_collection }
        #[cfg(not(test))]
        { true }
    }

    pub(super) fn function_is_retirement_candidate(&self, id: usize) -> bool {
        self.object_assigned_closures.contains(&id)
            || self.scope_retirement_enabled() && self.scope_assigned_closures.contains(&id)
    }

    fn active_roots_are_audited(&self) -> bool {
        let state = &self.transient_roots;
        #[cfg(test)]
        if self.recursive_evaluation_oracle { return false; }
        state.inhibited == 0 && self.call_depth == state.owned_call_depth && self.eval_depth == state.owned_eval_depth
            && self.evaluation_frames == state.evaluation_frames && self.evaluation_frame_slots == state.frame_slots
            && self.evaluation_argument_slots == state.argument_slots && self.active_array_joins.len() == state.outer_joins
            && (state.floor.is_some() || self.promises.reachability_job_is_registered(state.active_job_registrations))
    }

    /// Whether code of the page that starts now needs a floor, because native
    /// code around it can hold values without a root.
    pub(super) fn needs_floor(&self) -> bool {
        #[cfg(test)]
        if self.recursive_evaluation_oracle { return false; }
        !self.active_roots_are_audited()
    }

    #[inline(never)]
    pub(super) fn collect_plain_object_candidates_at_entry(&mut self) -> Result<(), Fault> {
        self.collect_plain_object_candidates_at_entry_with_window(false, 0)
    }

    #[inline(never)]
    pub(super) fn collect_plain_object_candidates_before_guarded_window(&mut self) -> Result<(), Fault> {
        self.collect_plain_object_candidates_at_entry_with_window(true, 0)
    }

    #[inline(never)]
    pub(super) fn collect_plain_object_candidates_for_slots(&mut self, required: usize) -> Result<(), Fault> {
        self.collect_plain_object_candidates_at_entry_with_window(false, required)
    }

    #[inline(never)]
    fn collect_plain_object_candidates_at_entry_with_window(&mut self, guarded_window: bool, required: usize) -> Result<(), Fault> {
        #[cfg(test)]
        if required != usize::MAX && super::transient_roots::COLLECT_FOR_EVERY_OBJECT.get() { return self.collect_in_test(); }
        let occupied = self.objects.len() - self.free_objects.len();
        let identity_limit = self.limits.heap.objects;
        let identity_reserve = identity_limit / 8;
        let available = identity_limit.saturating_sub(self.objects.len()).saturating_add(self.free_objects.len());
        // A long inhibited activation can consume free slots and fresh arena
        // capacity together, even when occupied slots remain below 7/8.
        let window_pressure = guarded_window && self.objects.len() >= identity_limit - identity_reserve
            && available <= identity_limit / 4;
        let allocation_demand = available < required;
        let identity_pressure = (occupied >= identity_limit - identity_reserve || window_pressure || allocation_demand)
            && (occupied >= self.next_object_identity_collection_at || occupied >= identity_limit || allocation_demand);
        let value_pressure = self.value_bytes >= self.limits.heap.retained_values - self.limits.heap.retained_values / 8
            && self.value_bytes >= self.next_object_collection_at_bytes;
        if (!identity_pressure && !value_pressure) || !self.active_roots_are_audited() {
            return Ok(());
        }
        let mut meter = Meter { remaining: Some(self.steps), deadline: self.job_deadline };
        let traced = self.trace_root_graph_candidate_policy(&[], true, true, true, false, RetirementCandidates::ObjectSlots, &mut meter);
        self.steps = meter.remaining.unwrap();
        let graph = traced.map_err(Fault::new)?;
        let prepared = (|| {
            let weak_refund = self.prepare_weak_collection_sweep(&graph, &mut meter)?;
            meter.charge(self.objects.len().saturating_mul(2)).map_err(Fault::new)?;
            let mut count = 0usize;
            let mut properties = 0usize;
            let mut bytes = weak_refund.1;
            for (id, object) in self.objects.handles() {
                if !graph.object_is_dead(id) { continue; }
                let property_count = object.properties.len().checked_add(object.symbol_properties.len())
                    .ok_or_else(|| Fault::new("Invalid object retirement accounting."))?;
                meter.charge(property_count.saturating_mul(2)).map_err(Fault::new)?;
                count = count.checked_add(1).ok_or_else(|| Fault::new("Invalid object retirement accounting."))?;
                properties = properties.checked_add(property_count).ok_or_else(|| Fault::new("Invalid object retirement accounting."))?;
                if let Some(iterator) = &object.iterator {
                    bytes = bytes.checked_add(iterator.retained_bytes()?)
                        .ok_or_else(|| Fault::new("Invalid iterator retirement accounting."))?;
                }
                let geometry = object.rect.map_or(0, |_| rect_api::BYTES) + object.geometry.as_ref().map_or(0, |_| matrix_api::Geometry::BYTES)
                    + object.font_face.as_ref().map_or(0, |_| font_face_api::BYTES);
                bytes = bytes.checked_add(geometry).ok_or_else(|| Fault::new("Invalid geometry retirement accounting."))?;
                for (name, property) in object.properties.iter() {
                    bytes = bytes.checked_add(name.byte_len()).and_then(|total| total.checked_add(property.value.bytes()))
                        .ok_or_else(|| Fault::new("Invalid object retirement accounting."))?;
                }
                for property in object.symbol_properties.values() {
                    bytes = bytes.checked_add(property.value.bytes())
                        .ok_or_else(|| Fault::new("Invalid object retirement accounting."))?;
                }
            }
            if properties > self.properties || bytes > self.value_bytes {
                return Err(Fault::new("Object retirement refunds exceed retained payload accounting."));
            }
            Ok((count, properties, bytes, weak_refund))
        })();
        self.steps = meter.remaining.unwrap();
        let (count, properties, bytes, weak_refund) = prepared?;
        self.free_objects.try_reserve_exact(count)
            .map_err(|_| Fault::new("Unable to reserve bounded object retirement slots."))?;
        if Instant::now() >= self.job_deadline {
            self.steps = 0;
            return Err(Fault::new("Execution time limit reached during reachability."));
        }
        self.commit_weak_collection_sweep(&graph, weak_refund);
        self.objects.free_all(&mut self.free_objects, |id, _| graph.object_is_dead(id));
        self.properties -= properties;
        self.value_bytes -= bytes - weak_refund.1;
        self.next_object_collection_at_bytes = self.value_bytes.saturating_add(8 * 1024 * 1024);
        if identity_pressure {
            // Keep a fraction of the initial reserve between optional sweeps.
            // Near the cap, a few newly occupied slots give a full scan little
            // chance to pay back its work. Hard allocation demand can retry.
            let minimum_growth = (identity_reserve / 8).max(1);
            let growth = |from| (identity_limit.saturating_sub(from) / 8).max(minimum_growth);
            let retry_from = if count < growth(occupied) {
                occupied
            } else {
                occupied - count
            };
            self.next_object_identity_collection_at = retry_from.saturating_add(growth(retry_from));
        }
        Ok(())
    }

    #[inline(never)]
    pub(super) fn collect_function_candidates_at_entry(&mut self) -> Result<(), Fault> {
        self.collect_plain_object_candidates_at_entry()?;
        self.collect_function_candidates(false)
    }

    #[inline(never)]
    pub(super) fn collect_before_function_literal(&mut self) -> Result<(), Fault> {
        #[cfg(test)]
        if self.transient_roots.disable_function_literal_collection { return Ok(()); }
        self.collect_function_candidates(true)
    }

    #[inline(never)]
    fn collect_function_candidates(&mut self, allocation_demand: bool) -> Result<(), Fault> {
        #[cfg(test)]
        if super::transient_roots::COLLECT_FOR_EVERY_OBJECT.get() {
            let steps = std::mem::replace(&mut self.steps, usize::MAX / 4);
            let result = self.collect_function_candidates_if(true, allocation_demand);
            self.steps = steps;
            return result;
        }
        self.collect_function_candidates_if(false, allocation_demand)
    }

    /// `always` is for tests that collect at every point where it can happen.
    fn collect_function_candidates_if(&mut self, always: bool, allocation_demand: bool) -> Result<(), Fault> {
        // Native code around the code of the page can hold any function.
        if self.transient_roots.floor.is_some() { return Ok(()); }
        #[cfg(test)]
        if self.function_arena.disable_collection { return Ok(()); }
        let include_scope = self.scope_retirement_enabled();
        let threshold = self.functions.capacity().saturating_mul(3) / 4;
        #[cfg(test)]
        let threshold = if self.limits.test_entry_arenas { self.limits.capacity.functions * 3 / 4 } else { threshold };
        let pressure = self.value_bytes >= self.limits.heap.retained_values - self.limits.heap.retained_values / 4;
        let demand = self.function_count_refused(1) || self.function_arena.free_is_empty_and_full(self.functions.len(), self.functions.capacity());
        let next_collection_at = if pressure {
            self.function_arena.next_collection_at
        } else {
            self.function_arena.next_collection_at.max(self.function_arena.low_yield_retry_at)
        };
        if self.object_assigned_closures.is_empty() && (!include_scope || self.scope_assigned_closures.is_empty())
            || !always && (self.function_arena.occupied < threshold && !pressure
                || self.function_arena.allocations < next_collection_at && !(allocation_demand && demand))
            || !self.active_roots_are_audited() {
            return Ok(());
        }
        let mut meter = Meter { remaining: Some(self.steps), deadline: self.job_deadline };
        // Production MUST include permanent API/Host export pins. The test-only
        // pin-disabled audit below exists to prove transient edges independently.
        let candidates = if include_scope { RetirementCandidates::ScopeFunctions } else { RetirementCandidates::Default };
        let traced = self.trace_root_graph_candidate_policy(&[], true, true, true, false, candidates, &mut meter);
        self.steps = meter.remaining.unwrap();
        let graph = traced.map_err(Fault::new)?;
        let prepared = (|| {
          let weak_refund = self.prepare_weak_collection_sweep(&graph, &mut meter)?;
          // Prepay each preflight/commit scan before inspecting its contents.
          // Failure paths retain this spent work, even if a later reserve fails.
          meter.charge((self.functions.len() + self.environments.len()) * 2).map_err(Fault::new)?;
          let mut functions = 0usize;
          let mut environments = 0usize;
          let mut scope_functions = 0usize;
          let mut bindings = 0usize;
          let mut bytes = weak_refund.1;
          for (id, function) in self.functions.handles() {
            if matches!(function, Function::Vacant) { continue; }
            if !graph.functions[id] {
                let Function::Script { lexical_this, .. } = function else { return Err(Fault::new("Unmarked non-Script function in retirement transaction.")); };
                if !self.function_is_retirement_candidate(id) || self.exported_function_roots.contains(&id) {
                    return Err(Fault::new("Unmarked function outside retirement candidate class."));
                }
                functions += 1;
                scope_functions += usize::from(self.scope_assigned_closures.contains(&id));
                bytes = bytes.checked_add(lexical_this.as_ref().map_or(0, Value::bytes))
                    .and_then(|bytes| bytes.checked_add(self.function_initial_names[id].as_ref().map_or(0, String::len)))
                    .ok_or_else(|| Fault::new("Invalid function retirement accounting."))?;
            } else if let Function::Script { environment, .. } = function {
                if !graph.environments[*environment] {
                    return Err(Fault::new("Retained function has an unmarked capture environment."));
                }
            }
          }
          for (id, environment) in self.environments.handles() {
            if graph.environments[id] { continue; }
            if let Some(environment) = environment {
                meter.charge((environment.bindings.len() + environment.arguments.as_ref().map_or(0, arguments::Pending::reachability_cost)
                    + usize::from(environment.invocation.is_some()) * 6) * 2).map_err(Fault::new)?;
                environments += 1;
                bindings = bindings.checked_add(environment.bindings.len()).ok_or_else(|| Fault::new("Invalid environment retirement accounting."))?;
                let retained = environment.bindings.values().filter_map(|binding| binding.value.as_ref()).map(Value::bytes)
                    .chain(environment.arguments.as_ref().map(arguments::Pending::bytes))
                    .chain(environment.invocation.as_ref().map(derived_context::Data::bytes));
                for retained in retained { bytes = bytes.checked_add(retained).ok_or_else(|| Fault::new("Invalid environment retirement accounting."))?; }
            }
          }
          if bindings > self.bindings || bytes > self.value_bytes { return Err(Fault::new("Retirement refunds exceed retained payload accounting.")); }
          Ok((functions, environments, scope_functions, weak_refund))
        })();
        self.steps = meter.remaining.unwrap();
        let (functions, environments, scope_functions, weak_refund) = prepared?;
        self.reserve_function_retirements(functions)?;
        self.reserve_environment_retirements(environments)?;
        if Instant::now() >= self.job_deadline {
            self.steps = 0;
            return Err(Fault::new("Execution time limit reached during reachability."));
        }
        self.commit_weak_collection_sweep(&graph, weak_refund);
        for slot in 0..self.functions.len() {
            let id = self.functions.handle_at(slot);
            if self.function_is_occupied(id) && !graph.functions[id] { self.vacate_function_slot_prepared(id, false, true); }
        }
        for slot in 0..self.environments.len() {
            let id = self.environments.handle_at(slot);
            if !graph.environments[id] { self.discard_environment(id); }
        }
        self.function_arena.collections = self.function_arena.collections.saturating_add(1);
        if allocation_demand { self.function_arena.demand_collections = self.function_arena.demand_collections.saturating_add(1); }
        self.function_arena.retired = self.function_arena.retired.saturating_add(functions);
        self.function_arena.environments_retired = self.function_arena.environments_retired.saturating_add(environments);
        self.function_arena.scope_retired = self.function_arena.scope_retired.saturating_add(scope_functions);
        let retry_window = (self.function_arena.occupied / 4).max(32);
        #[cfg(test)]
        let retry_window = if self.limits.test_entry_arenas { 32 } else { retry_window };
        let allocations = self.function_arena.allocations;
        let interval = if functions == 0 { retry_window } else { 32 };
        self.function_arena.next_collection_at = allocations.saturating_add(interval);
        // A small refund still leaves nearly the same graph to trace. Delay a
        // speculative retry unless allocation demand or retained pressure returns.
        self.function_arena.low_yield_retry_at = if functions != 0 && functions < retry_window {
            allocations.saturating_add(retry_window)
        } else {
            0
        };
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn retire_proven_inactive_candidate(&mut self, id: usize) -> Result<(), Fault> {
        let graph = if self.scope_retirement_enabled() { self.mark_scope_candidate_comparison(true) }
            else { self.mark_root_graph(&[], true, true) }.map_err(Fault::new)?;
        if graph.functions.get(id) != Some(false) { return Err(Fault::new("Candidate remains reachable.")); }
        if self.weak_collection_count == 0 { return self.retire_unreachable_script(id); }
        let mut meter = Meter { remaining: Some(self.steps), deadline: self.job_deadline };
        let prepared = self.prepare_weak_collection_sweep(&graph, &mut meter);
        self.steps = meter.remaining.unwrap();
        let refund = prepared?;
        let lexical_bytes = match &self.functions[id] {
            Function::Script { lexical_this, .. } => lexical_this.as_ref().map_or(0, Value::bytes),
            _ => return Err(Fault::new("Function is outside the unexported closure candidate class.")),
        };
        if refund.1.saturating_add(lexical_bytes).saturating_add(self.function_initial_names[id].as_ref().map_or(0, String::len)) > self.value_bytes {
            return Err(Fault::new("Retirement refunds exceed retained payload accounting."));
        }
        if Instant::now() >= self.job_deadline {
            self.steps = 0;
            return Err(Fault::new("Execution time limit reached during reachability."));
        }
        // The test helper can still refuse the requested slot. The prepared sweep
        // then runs synchronously, before any allocation can reuse that slot.
        self.retire_unreachable_script(id)?;
        self.commit_weak_collection_sweep(&graph, refund);
        Ok(())
    }

    pub(super) fn direct_object_closure_assignment(&self, program: &Rc<Program>, right: ExprId, reference: &Reference, value: &Value) -> Option<usize> {
        if !matches!(reference, Reference::Property(Value::Object(_), _) | Reference::UnitsProperty(Value::Object(_), _) | Reference::SymbolProperty(Value::Object(_), _)
            | Reference::ComputedProperty(Value::Object(_), _)) { return None; }
        let ExprKind::Function(template) = &program.exprs[right].kind else { return None; };
        let Value::Function(id) = value else { return None; };
        matches!(self.functions.get(*id), Some(Function::Script { program: actual, template: actual_template, .. })
            if Rc::ptr_eq(program, actual) && template == actual_template).then_some(*id)
    }

    // Only the syntactic expression's freshly created anonymous identity may be
    // tagged. All root/audit/inhibitor gates still apply to actual retirement.
    pub(super) fn fresh_anonymous_scope_closure(&self, program: &Rc<Program>, expression: ExprId, value: &Value) -> Option<usize> {
        let ExprKind::Function(template) = &program.exprs[expression].kind else { return None; };
        if program.templates[*template].name.is_some() { return None; }
        let Value::Function(id) = value else { return None; };
        matches!(self.functions.get(*id), Some(Function::Script { program: actual, template: actual_template, .. })
            if Rc::ptr_eq(program, actual) && template == actual_template).then_some(*id)
    }

    // Raw public Value IDs can be retained by an embedder after a call returns.
    // Pins are permanent until document/runtime teardown. ID-only sets are bounded
    // by the existing object/function arenas and never copy script payloads.
    pub(crate) fn pin_exported_value(&mut self, value: &Value) {
        match value {
            Value::Function(id) if self.function_is_occupied(*id) => { self.exported_function_roots.insert(*id); }
            Value::Object(id) if self.objects.get(*id).is_some() => { self.exported_object_roots.insert(*id); }
            _ => {}
        }
    }

    pub(crate) fn persistent_allocation_report(&self) -> String {
        match self.mark_persistent_functions(&[], true) {
            Ok(graph) => {
                let allocated = self.functions.iter().filter(|function| matches!(function, Function::Script { .. })).count();
                let reachable = self.functions.handles().filter(|(id, function)| graph.functions[*id] && matches!(function, Function::Script { .. })).count();
                drop(graph);
                let graph = match self.mark_root_graph(&[], true, true) {
                    Ok(graph) => graph,
                    Err(message) => return format!("Callable reachability unavailable: {message}\n"),
                };
                let candidates = self.object_assigned_closures.len();
                let unmarked = self.object_assigned_closures.iter().filter(|&&id| !graph.functions[id]).count();
                drop(graph);
                let scope_comparison = match self.mark_scope_candidate_comparison(true) {
                    Ok(graph) => {
                        let scope_only = self.scope_assigned_closures.iter().filter(|&&id| !graph.functions[id]).count();
                        let total = self.object_assigned_closures.union(&self.scope_assigned_closures)
                            .filter(|&&id| !graph.functions[id]).count();
                        let policy = if self.scope_retirement_enabled() { "enabled at audited entries" } else { "disabled" };
                        format!("Scope-binding mark-only comparison (inactive; permanent API pins retained): tagged={}; eligible unmarked={total}; scope unmarked={scope_only}. Production scope retirement remains {policy}; scope functions retired={}.", self.scope_assigned_closures.len(), self.function_arena.scope_retired)
                    }
                    Err(message) => format!("Scope-binding mark-only comparison unavailable: {message}"),
                };
                // Ordinary arrays retain managed values through their traced
                // properties/prototype and explicit persistent/transient roots.
                // Never re-seed discarded arrays: their unreachable slots may
                // now contain retired IDs, like unreachable plain objects.
                let arrays = self.objects.iter().filter(|object| object.length.is_some() && Self::plain_array_storage(object)).count();
                let array_comparison = format!("Ordinary arrays follow traced references: arrays={arrays}; other exotic seed roots retained. Proven-dead plain array/object slots may be reused at audited entries; free slots={}.\n{scope_comparison}", self.free_objects.len());
                let program_retention = format!("Program retention: programs={}; source-bytes={}; AST-nodes={}; regexp-accounting-bytes={}; pressure passes={}; programs retired={}. Regexp charges retained.",
                    self.programs.len(), self.retained_source, self.retained_ast, self.retained_regexp,
                    self.program_allocation.passes, self.program_allocation.retired);
                let history = if self.function_arena.collections == 0 { "No collection or slot reuse has occurred." } else { "Candidate function slots may be reused." };
                format!("Callable reachability (inactive stack; conservative native/Promise/API roots): Script allocated={allocated}; reachable={reachable}; exported function/object pins={}/{}. Object-assigned closure candidates={candidates}; unmarked with other functions/non-array exotic objects rooted={unmarked}. Conservative Script-entry collection: passes={}; functions retired={}; environments retired={}; occupied/high-water={}/{}; Script creations={}; slot allocations={}; Function-literal passes={}. {history} Object occupied/high-water={}/{}.\n{array_comparison}\n{program_retention}\nEvaluator root snapshots: {}; call-root scopes={}; completion-root scopes={}; peak ID references={}; active registrations=0. Script entries={}; uninhibited={}.\n",
                    self.exported_function_roots.len(), self.exported_object_roots.len(), self.function_arena.collections, self.function_arena.retired,
                    self.function_arena.environments_retired, self.function_arena.occupied, self.functions.len(), self.function_arena.script_created,
                    self.function_arena.allocations, self.function_arena.demand_collections,
                    self.objects.len() - self.free_objects.len(), self.objects.len(),
                    self.transient_roots.snapshots, self.transient_roots.call_scopes, self.transient_roots.completion_scopes, self.transient_roots.peak, self.transient_roots.script_entries, self.transient_roots.uninhibited_script_entries)
            }
            Err(message) => format!("Callable reachability unavailable: {message}\n"),
        }
    }

    fn mark_persistent_functions(&self, exported: &[Value], include_registered_exports: bool) -> Result<Graph, &'static str> {
        self.mark_root_graph(exported, include_registered_exports, false)
    }

    fn mark_root_graph(&self, exported: &[Value], include_registered_exports: bool, conservative_candidates: bool) -> Result<Graph, &'static str> {
        if self.call_depth != 0 || self.eval_depth != 0 || self.evaluation_frames != 0
            || self.evaluation_frame_slots != 0 || self.evaluation_argument_slots != 0
            || !self.active_array_joins.is_empty() || !self.promises.reachability_is_inactive()
            || !self.transient_registration_is_empty() {
            return Err("Mark-only snapshot requires inactive JavaScript; transient roots are not covered.");
        }
        self.trace_root_graph(exported, include_registered_exports, conservative_candidates, false)
    }

    #[cfg(test)]
    fn mark_audited_active_roots(&self, conservative_candidates: bool) -> Result<Graph, &'static str> {
        if !self.active_roots_are_audited() {
            return Err("Active mark-only audit requires complete registered guard ownership and uninhibited helpers.");
        }
        self.trace_root_graph(&[], false, conservative_candidates, true)
    }

    fn trace_root_graph(&self, exported: &[Value], include_registered_exports: bool,
        conservative_candidates: bool, transient: bool) -> Result<Graph, &'static str> {
        self.trace_root_graph_metered(exported, include_registered_exports, conservative_candidates, transient,
            &mut Meter { remaining: None, deadline: self.job_deadline })
    }

    fn trace_root_graph_metered(&self, exported: &[Value], include_registered_exports: bool,
        conservative_candidates: bool, transient: bool, meter: &mut Meter) -> Result<Graph, &'static str> {
        self.trace_root_graph_array_policy(exported, include_registered_exports, conservative_candidates, transient, false, meter)
    }

    fn plain_array_storage(object: &Object) -> bool {
        object.arguments.is_none() && object.iterator.is_none() && Self::has_plain_storage(object)
    }

    fn has_plain_storage(object: &Object) -> bool { object.rect.is_none() && object.geometry.is_none() && object.font_face.is_none() && Self::has_no_other_storage(object) }

    /// A rectangle, a point, a quadrilateral, a matrix or a font face.
    fn has_only_geometry(object: &Object) -> bool {
        (object.rect.is_some() || object.geometry.is_some() || object.font_face.is_some()) && object.arguments.is_none() && object.iterator.is_none() && Self::has_no_other_storage(object)
    }

    fn has_no_other_storage(object: &Object) -> bool {
        !object.error_data && !object.window_named_properties && object.date.is_none() && object.headers.is_none() && object.response.is_none() && object.blob.is_none() && object.media_source.is_none() && object.source_buffer.is_none() && object.file_reader.is_none() && object.form_data.is_none() && object.request.is_none() && object.fetch_body_stream.is_none() && object.writable_stream.is_none() && object.stream_strategy.is_none() && object.url.is_none() && object.dom_exception.is_none() && object.primitive.is_none()
            && object.promise.is_none() && object.binary.is_none() && object.crypto_key.is_none() && object.collection.is_none()
            && object.generator.is_none() && object.text.is_none() && object.regexp.is_none() && object.error_name.is_none()
            && object.proxy.is_none()
    }

    fn trace_root_graph_array_policy(&self, exported: &[Value], include_registered_exports: bool,
        conservative_candidates: bool, transient: bool, keep_array_seeds: bool, meter: &mut Meter) -> Result<Graph, &'static str> {
        self.trace_root_graph_candidate_policy(exported, include_registered_exports, conservative_candidates,
            transient, keep_array_seeds, RetirementCandidates::Default, meter)
    }

    fn mark_scope_candidate_comparison(&self, include_registered_exports: bool) -> Result<Graph, &'static str> {
        if self.call_depth != 0 || self.eval_depth != 0 || self.evaluation_frames != 0
            || self.evaluation_frame_slots != 0 || self.evaluation_argument_slots != 0
            || !self.active_array_joins.is_empty() || !self.promises.reachability_is_inactive()
            || !self.transient_registration_is_empty() {
            return Err("Scope comparison requires inactive JavaScript.");
        }
        self.trace_root_graph_candidate_policy(&[], include_registered_exports, true, false, false, RetirementCandidates::ScopeFunctions,
            &mut Meter { remaining: None, deadline: self.job_deadline })
    }

    fn trace_root_graph_candidate_policy(&self, exported: &[Value], include_registered_exports: bool,
        conservative_candidates: bool, transient: bool, keep_array_seeds: bool,
        candidates: RetirementCandidates, meter: &mut Meter) -> Result<Graph, &'static str> {
        meter.charge(self.objects.len() + self.functions.len() * 4 + self.environments.len())?;
        let nonempty_weak_collection_limit = self.weak_collection_count.min(self.collection_entries);
        meter.charge(nonempty_weak_collection_limit)?;
        let mut graph = Graph::new(self)?;
        // Fixed-size intrinsic families include current and parked main blocks,
        // even when no child realm exists. Error-family maps have bounded keys.
        meter.charge(self.transient_roots.roots.len() + 2
            + (1 + usize::from(self.parked_main_roots.is_some()) + self.intrinsic_realms.len()) * 256
            + self.host_objects.len() + self.native_symbol_backings.len() + self.host_method_values.len() + exported.len()
            + self.exported_function_roots.len() + self.exported_object_roots.len())?;
        graph.origin = "transient";
        if transient { for &edge in &self.transient_roots.roots { graph.add(edge); } }
        graph.origin = "invocation";
        if let Some(context) = self.invocation {
            graph.add(Edge::Environment(context.environment));
        }
        graph.origin = "environments";
        graph.add(Edge::Environment(0));
        graph.add(Edge::Environment(self.global_environment));
        for realm in &self.intrinsic_realms { graph.add(Edge::Environment(realm.global_environment)); }
        let floor = self.transient_roots.floor.unwrap_or(0);
        let held_from = self.transient_roots.held_from.unwrap_or(u64::MAX);
        if floor != 0 {
            graph.older.try_reserve_exact(self.objects.len()).map_err(|_| "Unable to allocate bounded reachability scratch.")?;
            graph.older.extend(self.objects.iter().map(|object| object.serial < floor));
        }
        graph.origin = "function seeds";
        for (id, function) in self.functions.handles() {
            meter.charge(1)?;
            if !matches!(function, Function::Vacant) && (!matches!(function, Function::Script { .. }) || conservative_candidates && !(self.object_assigned_closures.contains(&id)
                || candidates == RetirementCandidates::ScopeFunctions && self.scope_assigned_closures.contains(&id))) {
                graph.add(Edge::Function(id));
            }
        }
        graph.origin = "host objects";
        for &id in self.host_objects.values() { graph.add(Edge::Object(id)); }
        graph.origin = "native symbol backings";
        for &(_,_,id) in &self.native_symbol_backings { graph.add(Edge::Object(id)); }
        graph.origin = "host method values";
        for value in self.host_method_values.values().chain(exported) { Edge::value(value, &mut |edge| graph.add(edge)); }
        graph.origin = "handler attributes";
        meter.charge(self.content_handlers.len())?;
        for &id in &self.content_handlers { graph.add(Edge::Function(id)); }
        graph.origin = "history cache";
        if let Some(state) = &self.history_graph_cache { Edge::value(&state.value, &mut |edge| graph.add(edge)); }
        graph.origin = "exports";
        if include_registered_exports {
            for &id in &self.exported_function_roots { graph.add(Edge::Function(id)); }
            for &id in &self.exported_object_roots { graph.add(Edge::Object(id)); }
        }
        // Conservatively preserve all Promise metadata and pending rejection
        // reporting. This is intentionally broader than eventual precise roots.
        graph.origin = "conservative objects";
        for (id, object) in self.objects.handles() {
            meter.charge(1)?;
            // An older object that can be freed was alive at the last sweep, so
            // all that it names is there. Others, like a proxy, can name an
            // object that is gone. They stay, and so does what they name if
            // native code can still use them, since that is older too.
            if object.serial < floor && graph.object_shapes[slot(id)].can_be_freed()
                || object.serial >= held_from && graph.object_shapes[slot(id)] != ObjectShape::Retired { graph.add(Edge::Object(id)); }
            match graph.object_shapes[slot(id)] {
                ObjectShape::Retired => continue,
                ObjectShape::Ordinary => {
                    if conservative_candidates && keep_array_seeds && object.length.is_some() {
                        graph.add(Edge::Object(id));
                    }
                    continue;
                }
                // These types have traced edges. Keep their seeds in passes
                // that leave the object slots in place.
                ObjectShape::Arguments | ObjectShape::Iterator | ObjectShape::Geometry
                    if candidates == RetirementCandidates::ObjectSlots => continue,
                ObjectShape::Arguments | ObjectShape::Iterator | ObjectShape::Geometry | ObjectShape::Native => {}
            }
            if self.weak_collection_count != 0 && object.collection.as_ref().is_some_and(collections::Data::is_weak_collection) {
                if object.collection.as_ref().unwrap().weak_slot_count() != 0 {
                    if graph.weak_collections.len() >= nonempty_weak_collection_limit {
                        return Err("Invalid weak collection entry accounting.");
                    }
                    graph.weak_collections.push(id);
                }
                // Its ordinary properties/prototype follow normal roots, but
                // weak entries must not seed the collection, its keys or its values.
                continue;
            }
            // A wrapper is not an opaque native root. Its target/handler edges
            // exist only after the wrapper is independently reached.
            if object.proxy.is_some() { continue; }
            if object.promise.is_some() || conservative_candidates { graph.add(Edge::Object(id)); }
        }
        graph.origin = "promises";
        meter.charge(self.promises.reachability_cost())?;
        self.promises.reachability_edges(&mut |edge| graph.add(edge));
        graph.origin = "body reads";
        meter.charge(self.body_read_tasks.len().saturating_mul(3))?;
        self.body_read_tasks.reachability_edges(&mut |edge| graph.add(edge));
        graph.origin = "mutations";
        meter.charge(self.mutations.reachability_cost())?;
        self.mutations.reachability_edges(&mut |edge| graph.add(edge));
        graph.origin = "fonts";
        meter.charge(self.font_set.reachability_cost())?;
        self.font_set.reachability_edges(&mut |edge| graph.add(edge));
        graph.origin = "walkers";
        if let Some(prototype) = self.walkers.prototype {
            meter.charge(1)?;
            graph.add(Edge::Object(prototype));
        }
        if let Some(prototype) = self.node_iterators.prototype {
            meter.charge(1)?;
            graph.add(Edge::Object(prototype));
        }
        graph.origin = "intrinsics";
        self.reachability_intrinsic_edges(&mut |edge| graph.add(edge));
        loop {
            self.trace_strong_edges(&mut graph, meter)?;
            if graph.weak_collections.is_empty() { break; }
            self.trace_weak_values(&mut graph, meter)?;
            if graph.pending.is_empty() { break; }
        }
        if graph.invalid { Err("A retained root has no valid arena entry; snapshot rejected.") } else { Ok(graph) }
    }

    fn trace_strong_edges(&self, graph: &mut Graph, meter: &mut Meter) -> Result<(), &'static str> {
        while let Some(edge) = graph.pending.pop() {
            meter.charge(1)?;
            graph.origin = "strong edge";
            graph.source = Some(edge);
            match edge {
                Edge::Environment(id) => {
                    let mut add = |edge| graph.add(edge);
                    let Some(environment) = self.environments[id].as_ref() else { add(Edge::Environment(usize::MAX)); continue; };
                    meter.charge(2 + environment.bindings.len() * 2 + environment.arguments.as_ref().map_or(0, arguments::Pending::reachability_cost)
                        + usize::from(environment.invocation.is_some()) * 6)?;
                    if let Some(parent) = environment.parent { add(Edge::Environment(parent)); }
                    for binding in environment.bindings.values() {
                        if let Some(value) = &binding.value { Edge::value(value, &mut add); }
                    }
                    if let Some(pending) = &environment.arguments { pending.reachability_edges(&mut add); }
                    if let Some(invocation) = &environment.invocation { invocation.reachability_edges(&mut add); }
                }
                Edge::Function(id) => {
                    let mut add = |edge| graph.add(edge);
                    meter.charge(16 + match &self.functions[id] { Function::Bound(bound) => bound.reachability_cost(), _ => 0 })?;
                    let Some(&properties) = self.function_properties.get(id) else { add(Edge::Object(usize::MAX)); continue; };
                    // A function that is being made has none at its first allocation.
                    if properties != usize::MAX { add(Edge::Object(properties)); }
                    match &self.functions[id] {
                        Function::Script { environment, lexical_this, lexical_invocation, home_object, .. } => {
                            add(Edge::Environment(*environment));
                            if let Some(value) = lexical_this { Edge::value(value, &mut add); }
                            if let Some(context) = lexical_invocation {
                                add(Edge::Environment(context.environment));
                            }
                            if let Some(home) = home_object { Edge::value(&home.value(), &mut add); }
                        }
                        Function::Native(Builtin::ProxyRevoke(Some(proxy))) => {
                            meter.charge(1)?;
                            add(Edge::Object(*proxy));
                        }
                        Function::Bound(bound) => bound.reachability_edges(&mut add),
                        Function::Promise(closure) => closure.reachability_edges(&mut add),
                        _ => {}
                    }
                }
                Edge::Object(id) => {
                    let ordinary = graph.object_shapes[slot(id)] == ObjectShape::Ordinary;
                    let mut add = |edge| graph.add(edge);
                    let object = &self.objects[id];
                    let property_steps = (object.properties.len() + object.symbol_properties.len()) * 4;
                    // Ordinary slots still check external walker filters,
                    // prototype, and property edges. The native storage
                    // probes and their fixed allowance are unnecessary.
                    let overhead = if ordinary { 16 } else {
                        32 + object.collection.as_ref().map_or(0, collections::Data::reachability_cost)
                            + object.promise.as_ref().map_or(0, promises::Data::reachability_cost)
                            + object.generator.as_ref().map_or(0, generator_functions::State::reachability_cost)
                            + object.form_data.as_deref().map_or(0, form_data_api::Data::reachability_cost)
                            + usize::from(object.proxy.is_some()) * 2
                    };
                    meter.charge(overhead + property_steps)?;
                    if let Some(filter) = self.walkers.filter_value(id) {
                        meter.charge(1)?;
                        Edge::value(&filter, &mut add);
                    }
                    if let Some(filter) = self.node_iterators.filter_value(id) {
                        meter.charge(1)?;
                        Edge::value(&filter, &mut add);
                    }
                    if !ordinary {
                        if let Some(proxy_objects::ProxyData::Live { target, handler }) = object.proxy {
                            add(Edge::Object(target));
                            add(Edge::Object(handler));
                        }
                    }
                    if let Some(prototype) = object.prototype {
                        add(match prototype { Ordinary::Object(id) => Edge::Object(id), Ordinary::Function(id) => Edge::Function(id) });
                    }
                    for property in object.properties.values().chain(object.symbol_properties.values()) {
                        if let StoredValue::Value(value) = &property.value { Edge::value(value, &mut add); }
                        if let Some(accessors) = property.accessor {
                            for id in [accessors.get, accessors.set].into_iter().flatten() { add(Edge::Function(id)); }
                        }
                    }
                    if ordinary { continue; }
                    if let Some(arguments) = &object.arguments {
                        if !arguments.mapped.is_empty() { add(Edge::Environment(arguments.environment)); }
                    }
                    if let Some(binary) = &object.binary { binary.reachability_edges(&mut add); }
                    if let Some(reader) = &object.file_reader {
                        meter.charge(1)?;
                        if let Some(value) = reader.completed_object() { add(Edge::Object(value)); }
                    }
                    if let Some(collection) = &object.collection { collection.reachability_edges(&mut add); }
                    if let Some(iterator) = &object.iterator { iterator.reachability_edges(&mut add); }
                    if let Some(generator) = &object.generator { generator.reachability_edges(&mut add); }
                    if let Some(geometry) = &object.geometry { geometry.reachability_edges(&mut add); }
                    if let Some(face) = &object.font_face { face.reachability_edges(&mut add); }
                    if let Some(url) = &object.url { url.reachability_edges(&mut add); }
                    if let Some(headers) = &object.headers { headers.reachability_edges(&mut add); }
                    if let Some(form_data) = &object.form_data { form_data.reachability_edges(&mut add); }
                    if let Some(response) = &object.response { response.reachability_edges(&mut add); }
                    if let Some(request) = &object.request { request.reachability_edges(&mut add); }
                    if let Some(stream) = &object.fetch_body_stream { stream.reachability_edges(&mut add); }
                    if let Some(stream) = &object.writable_stream { stream.reachability_edges(&mut add); }
                    if let Some(promise) = &object.promise { promise.reachability_edges(&mut add); }
                }
            }
        }
        Ok(())
    }

    // A newly marked value may supply a key or map for the following pass.
    fn trace_weak_values(&self, graph: &mut Graph, meter: &mut Meter) -> Result<(), &'static str> {
        meter.charge(graph.weak_collections.len())?;
        for index in 0..graph.weak_collections.len() {
            let id = graph.weak_collections[index];
            if !graph.can_be_held(id) { continue; }
            let data = self.objects[id].collection.as_ref().unwrap();
            // WeakSet membership has no value edge to trace.
            if !data.is_weak_map() { continue; }
            meter.charge(data.weak_slot_count().saturating_mul(2))?;
            for (key, value) in data.weak_entries() {
                if graph.weak_key_live(key) { Edge::value(value, &mut |edge| graph.add(edge)); }
            }
        }
        Ok(())
    }
}

#[test]
fn vacant_function_handles_are_rejected_by_dispatch_reflection_and_graph_roots() {
    struct NoHost;
    impl Host for NoHost {
        fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected get") }
        fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected set") }
        fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected call") }
    }
    let mut runtime = Runtime::new();
    runtime.execute("var holder={};holder.fn=function gone(){};holder.fn=null;0;", &mut NoHost).unwrap();
    let id = *runtime.object_assigned_closures.iter().next().unwrap();
    runtime.retire_proven_inactive_candidate(id).unwrap();
    runtime.pin_exported_value(&Value::Function(id));
    assert!(!runtime.exported_function_roots.contains(&id));
    assert!(runtime.ordinary_id(Ordinary::Function(id)).is_err());
    assert!(runtime.function_source(id).is_err());
    assert!(runtime.from_constructor(&Value::Function(id)).is_err());
    assert!(runtime.bind_function(id, &[], &mut NoHost).is_err());
    assert!(runtime.call_value(Value::Function(id), &[], Value::Undefined, &mut NoHost).is_err());
    assert!(runtime.construct_value(Value::Function(id), &[], &mut NoHost).is_err());
    assert!(runtime.mark_root_graph(&[Value::Function(id)], true, true).is_err());
    assert!(runtime.mark_root_graph(&[], true, true).is_ok());
    assert!(runtime.transient_registration_is_empty());
}

#[test]
fn array_seed_comparison_distinguishes_discarded_cycles_without_mutation_or_callbacks() {
    struct NoHost;
    impl Host for NoHost {
        fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected get") }
        fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected set") }
        fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected call") }
    }
    let mut runtime = Runtime::new();
    runtime.execute("function build(n){var state=n,c={},a=[c];c.write=function(v){state=v;};c.read=function(){return state;};c.back=a;return a;}var kept=build(71);build(72);0;", &mut NoHost).unwrap();
    let before = (runtime.function_arena.occupied, runtime.objects.len(), runtime.bindings, runtime.value_bytes,
        runtime.job_usage(), runtime.job_deadline, runtime.function_arena.collections);
    // Retain the original pre-collection root-policy comparison explicitly.
    let current = runtime.trace_root_graph_array_policy(&[], true, true, false, true,
        &mut Meter { remaining: None, deadline: runtime.job_deadline }).unwrap();
    assert_eq!(runtime.object_assigned_closures.iter().filter(|&&id| current.functions[id]).count(), 4);
    let compared = runtime.trace_root_graph_array_policy(&[], true, true, false, false,
        &mut Meter { remaining: None, deadline: runtime.job_deadline }).unwrap();
    assert_eq!(runtime.object_assigned_closures.iter().filter(|&&id| compared.functions[id]).count(), 2);
    let report = runtime.persistent_allocation_report();
    assert!(report.contains("unmarked with other functions/non-array exotic objects rooted=2"), "{report}");
    assert!(report.contains("Ordinary arrays follow traced references"), "{report}");
    assert_eq!((runtime.function_arena.occupied, runtime.objects.len(), runtime.bindings, runtime.value_bytes,
        runtime.job_usage(), runtime.job_deadline, runtime.function_arena.collections), before);
    assert_eq!(runtime.execute("kept[0].write(83);kept[0].read();", &mut NoHost).unwrap().to_number(), 83.0);
}

#[test]
fn audited_script_constructor_bodies_keep_receiver_prototype_arguments_and_result_handoffs() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static BODIES: AtomicUsize = AtomicUsize::new(0);
    static NATIVE_EXECUTORS: AtomicUsize = AtomicUsize::new(0);
    struct NoHost;
    impl Host for NoHost {
        fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected get") }
        fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected set") }
        fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected call") }
    }
    fn observe(runtime: &Runtime, function: usize, args: &[Value], this: &Value) {
        let StoredValue::Value(Value::String(name)) = &runtime.objects[runtime.function_properties[function]].properties["name"].value else { panic!("fixture data name") };
        if name == "nativeExecutor" {
            // The constructor of promises around it can hold any older value.
            assert!(runtime.transient_roots.floor.is_some());
            assert!(runtime.mark_audited_active_roots(false).unwrap().functions[function]);
            NATIVE_EXECUTORS.fetch_add(1, Ordering::Relaxed);
        }
        if !matches!(name.as_str(), "Item" | "Returns" | "Thrower") { return; }
        assert_eq!(runtime.transient_roots.inhibited, 0);
        let graph = runtime.mark_audited_active_roots(false).unwrap();
        let Value::Object(receiver) = this else { panic!("constructed receiver") };
        assert!(graph.objects[*receiver]);
        assert!(graph.functions[function]);
        if let Some(prototype) = runtime.objects[*receiver].prototype {
            assert!(match prototype { Ordinary::Object(id) => graph.objects[id], Ordinary::Function(id) => graph.functions[id] });
        }
        for value in args {
            match value { Value::Object(id) => assert!(graph.objects[*id]), Value::Function(id) => assert!(graph.functions[*id]), _ => {} }
        }
        BODIES.fetch_add(1, Ordering::Relaxed);
    }
    let mut runtime = Runtime::new();
    runtime.transient_roots.script_input_observer = Some(observe);
    runtime.execute(r#"
var seen;
function Item(fn,arg){seen=this;this.fn=fn;this.arg=arg;Item.prototype={later:1};return 17;}
Item.prototype={original:1};
var bound=Item.bind({wrong:1},function(){return 19;},{value:23}),chained=bound.bind({wrong:2});
var first=new chained();
if(first!==seen||first.original!==1||first.fn()!==19||first.arg.value!==23||first.wrong!==undefined)throw 'bound construction';
var second=new Item(function(){return 29;},{value:31});
if(second===first||second!==seen||second.later!==1||second.original!==undefined||first.original!==1)throw 'prototype snapshot';
function Returns(){this.discarded=true;return {override:37};}
if(new Returns().override!==37)throw 'object return';
function Thrower(){throw {reason:41};}
try{new Thrower();throw 'accepted throw';}catch(e){if(e.reason!==41)throw e;}
new Promise(function nativeExecutor(resolve){resolve(43);});
"#, &mut NoHost).unwrap();
    assert_eq!(BODIES.load(Ordering::Relaxed), 4);
    assert_eq!(NATIVE_EXECUTORS.load(Ordering::Relaxed), 1);
    assert!(runtime.transient_registration_is_empty());
    runtime.define_global("native", Value::Host(7)).unwrap();
    let error = runtime.execute("var ran=false;function Broken(){ran=true;}Broken.prototype=native;new Broken();", &mut NoHost).unwrap_err();
    assert!(error.contains("Native host object prototypes are not implemented"));
    assert!(runtime.transient_registration_is_empty());
    runtime.begin_job();
    assert!(matches!(runtime.execute("ran;", &mut NoHost).unwrap(), Value::Bool(false)));
}

#[test]
fn active_mark_audit_covers_forwarders_completions_and_popped_jobs_without_export_pins() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static AUDITS: AtomicUsize = AtomicUsize::new(0);
    static JOBS: AtomicUsize = AtomicUsize::new(0);
    static COMPLETIONS: AtomicUsize = AtomicUsize::new(0);
    struct EvalHost;
    impl Host for EvalHost {
        fn allow_eval(&mut self) -> Result<bool, String> { Ok(true) }
        fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected get") }
        fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected set") }
        fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected call") }
    }
    fn observe(runtime: &Runtime, function: usize, args: &[Value], this: &Value) {
        if runtime.transient_roots.inhibited != 0 {
            assert!(runtime.mark_audited_active_roots(false).is_err());
            return;
        }
        let before = (runtime.functions.len(), runtime.objects.len(), runtime.bindings, runtime.value_bytes, runtime.job_usage());
        let graph = runtime.mark_audited_active_roots(false).unwrap();
        assert!(graph.functions[function]);
        for value in args.iter().chain(std::iter::once(this)) {
            match value {
                Value::Object(id) => assert!(graph.objects[*id]),
                Value::Function(id) => assert!(graph.functions[*id]),
                _ => {}
            }
        }
        // Declarations have no private named-expression binding. Inspect the
        // fixture's unchanged own data name without invoking a public getter.
        let name = |id: usize| match &runtime.objects[runtime.function_properties[id]].properties["name"].value {
            StoredValue::Value(Value::String(name)) => Some(name.as_str()), _ => None,
        };
        if name(function) == Some("checkpoint") {
            let phase = runtime.environment(runtime.global_environment).bindings["phase"].value.as_ref().unwrap().to_number() as usize;
            let expected = ["hiddenReturn", "hiddenThrow", "hiddenLoop", "hiddenList", "hiddenSwitch", "hiddenFor"][phase - 1];
            let id = (0..runtime.functions.len()).map(|slot| runtime.functions.handle_at(slot)).rfind(|&id| name(id) == Some(expected)).unwrap();
            assert!(graph.functions[id], "lost pending {expected}");
            COMPLETIONS.fetch_or(1 << (phase - 1), Ordering::Relaxed);
            let discarded = (0..runtime.functions.len()).map(|slot| runtime.functions.handle_at(slot)).find(|&id| name(id) == Some("discarded")).unwrap();
            assert!(!graph.functions[discarded], "dead constructor/capture cycle became a root");
        }
        for (label, bit) in [("callback", 1), ("reaction", 2), ("thenableMethod", 4)] {
            if name(function) == Some(label) { JOBS.fetch_or(bit, Ordering::Relaxed); }
        }
        AUDITS.fetch_add(1, Ordering::Relaxed);
        assert_eq!((runtime.functions.len(), runtime.objects.len(), runtime.bindings, runtime.value_bytes, runtime.job_usage()), before);
    }
    let mut runtime = Runtime::new();
    runtime.execute("(function discarded(){});0;", &mut EvalHost).unwrap();
    runtime.transient_roots.script_input_observer = Some(observe);
    runtime.execute(r#"
function checkpoint(){return undefined;}var phase=1;
function returning(){try{return function hiddenReturn(){return 71;};}finally{checkpoint();}}
if(returning()()!==71)throw 'return';
phase=2;try{try{throw function hiddenThrow(){return 72;};}finally{checkpoint();}}catch(e){if(e()!==72)throw 'throw';}
phase=3;eval('var n=0;while(n++<2){if(n===1)(function hiddenLoop(){});else{checkpoint();break;}}');
phase=4;eval('(function hiddenList(){});var ignored=checkpoint();');
phase=5;switch((function hiddenSwitch(){})){case checkpoint():throw 'matched';default:break;}
phase=6;for(var i=0;i<2;checkpoint()){i++;(function hiddenFor(){});}
function f(v){return v;}f.call(null,{});f.apply(null,[{}]);f.bind(null,{})();
var getter={get value(){return f({});}};getter.value;
eval('f({});');(0,eval)('f({});');
var scoped=eval("'use strict';var retained=79;(function heldEval(){return retained;});");
if(scoped()!==79)throw 'eval scope';
function nestedEval(){return eval('f({});');}nestedEval();
function throwingEval(){try{eval('throw 17;');}catch(e){return e;}}
if(throwingEval()!==17)throw 'eval recovery';
var privateBound=(function receiverFactory(){var privateReceiver={value:83};function readPrivate(){return this.value;}return readPrivate.bind(privateReceiver).bind({value:0});})();
if(privateBound()!==83)throw 'private bound receiver';
queueMicrotask(function callback(){f({});});Promise.resolve(1).then(function reaction(){f({});});
Promise.resolve({then:function thenableMethod(resolve){f({});resolve(2);}});
[1].map(function guarded(){f({});});
"#, &mut EvalHost).unwrap();
    assert!(runtime.microtask_checkpoint(&mut EvalHost).unwrap().is_empty());
    assert_eq!(JOBS.load(Ordering::Relaxed), 7);
    assert_eq!(COMPLETIONS.load(Ordering::Relaxed), 63);
    assert!(AUDITS.load(Ordering::Relaxed) > 25);
    assert!(runtime.transient_registration_is_empty());
}

#[test]
fn active_mark_audit_rejects_unowned_guards_inhibitors_and_invalid_transient_handles() {
    let mut runtime = Runtime::new();
    assert!(runtime.mark_audited_active_roots(true).is_ok());
    runtime.call_depth = 1;
    assert!(runtime.mark_audited_active_roots(true).is_err());
    runtime.call_depth = 0;
    runtime.eval_depth = 1;
    assert!(runtime.mark_audited_active_roots(true).is_err());
    runtime.eval_depth = 0;
    runtime.evaluation_frames = 1;
    assert!(runtime.mark_audited_active_roots(true).is_err());
    runtime.evaluation_frames = 0;
    let marker = runtime.inhibit_transient_collection();
    assert!(runtime.mark_audited_active_roots(true).is_err());
    runtime.restore_transient_marker(marker);
    runtime.transient_roots.active_job_registrations = 1;
    assert!(runtime.mark_audited_active_roots(true).is_err());
    runtime.transient_roots.active_job_registrations = 0;
    runtime.recursive_evaluation_oracle = true;
    assert!(runtime.mark_audited_active_roots(true).is_err());
    runtime.recursive_evaluation_oracle = false;
    let marker = runtime.root_marker();
    runtime.push_transient_root(Edge::Function(usize::MAX)).unwrap();
    assert!(runtime.mark_audited_active_roots(true).is_err());
    runtime.restore_root_marker(marker);
    assert!(runtime.transient_registration_is_empty());
}

#[test]
fn replaced_cell_cycles_are_unreachable_without_losing_exported_or_live_state() {
    struct NoHost;
    impl Host for NoHost {
        fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected get") }
        fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected set") }
        fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected call") }
    }
    let mut runtime = Runtime::new();
    // This case audits marking against the original unreclaimed graph.
    runtime.function_arena.disable_collection = true;
    runtime.execute("var slots=[],first;var model=Object.create(Object.prototype,{payload:{get:function(){return this.read();}}});function replace(value){var state=value;var cell=Object.create(model);cell.write=function(next){state=next;};cell.read=function(){return state;};slots[0]=cell;return cell;}for(var i=0;i<64;i++){var current=replace(i);if(i===0)first=current;current.write(i*2);if(current.payload!==i*2)throw 'state';}", &mut NoHost).unwrap();
    let exported = runtime.execute("var saved=replace(99);var outward=saved.read;saved=null;outward=null;slots[0]=current;", &mut NoHost).unwrap();
    // Capture an actual handle separately, then remove its script-visible name.
    let exported_function = runtime.execute("var escaped=replace(100).read;escaped;", &mut NoHost).unwrap();
    runtime.execute("escaped=null;slots[0]=current;", &mut NoHost).unwrap();
    let before = (runtime.functions.len(), runtime.objects.len(), runtime.bindings, runtime.value_bytes, runtime.job_usage());
    let graph = runtime.mark_persistent_functions(&[exported, exported_function.clone()], false).unwrap();
    let scripts = runtime.functions.handles().filter(|(id, function)| graph.functions[*id] && matches!(function, Function::Script { .. })).count();
    let total = runtime.functions.iter().filter(|function| matches!(function, Function::Script { .. })).count();
    assert!(total >= 134 && scripts < 16, "total={total}; marked={scripts}");
    let Value::Function(id) = exported_function else { panic!("function export") };
    assert!(graph.functions[id]);
    assert_eq!((runtime.functions.len(), runtime.objects.len(), runtime.bindings, runtime.value_bytes, runtime.job_usage()), before);
    assert_eq!(runtime.invoke(Value::Function(id), &[], Value::Undefined, &mut NoHost).unwrap().to_number(), 100.0);
    println!("Original replaced-cell graph: total Script={total}, persistent/export-root reachable={scripts}; no slots collected or reused.");
    runtime.call_depth = 1;
    assert!(runtime.mark_persistent_functions(&[], false).is_err());
}

#[test]
fn persistent_graph_keeps_opaque_storage_accessors_arguments_and_pending_jobs() {
    struct NoHost;
    impl Host for NoHost {
        fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected get") }
        fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected set") }
        fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected call") }
    }
    for (label, setup) in [
        ("symbol", "var holder={};holder[Symbol('slot')]=candidate;"),
        ("accessor", "var holder={};Object.defineProperty(holder,'x',{get:candidate});"),
        ("map key", "var holder=new Map([[candidate,17]]);"),
        ("set value", "var holder=new Set([candidate]);"),
        ("iterator source", "var holder=[candidate].values();"),
        ("bound receiver", "var holder=(function(){return this.value;}).bind({value:candidate});"),
        ("mapped arguments", "var holder=(function(f){var a=arguments;f=candidate;return a;})(0);"),
        ("pending strict arguments", "var holder=(function(f){'use strict';f=null;return ()=>arguments[0];})(candidate);"),
        ("view buffer", "var holder=(function(f){var b=new ArrayBuffer(2);b.saved=f;return new DataView(b);})(candidate);"),
        ("query owner", "var holder=(function(f){var u=new URL('https://example.com/?a=b');u.saved=f;return u.searchParams;})(candidate);"),
        ("fulfilled promise", "var holder=Promise.resolve(candidate);"),
        ("unreported rejection", "Promise.reject(candidate);"),
        ("finally closure", "Promise.resolve(0).finally(candidate);"),
        ("queued callback", "queueMicrotask(candidate);"),
    ] {
        let mut runtime = Runtime::new();
        let candidate = runtime.execute(&format!("var candidate=function(){{return 42;}};{setup}candidate;"), &mut NoHost).unwrap();
        let Value::Function(id) = candidate else { panic!("candidate") };
        runtime.execute("candidate=null;", &mut NoHost).unwrap();
        let before = (runtime.functions.len(), runtime.objects.len(), runtime.bindings, runtime.value_bytes, runtime.job_usage());
        let graph = runtime.mark_persistent_functions(&[], false).unwrap();
        assert!(graph.functions[id], "lost {label}");
        assert_eq!((runtime.functions.len(), runtime.objects.len(), runtime.bindings, runtime.value_bytes, runtime.job_usage()), before, "{label}");
    }
}

#[test]
fn api_exports_are_permanent_deduplicated_roots_without_payload_or_work_copies() {
    struct NoHost;
    impl Host for NoHost {
        fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected get") }
        fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected set") }
        fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected call") }
    }
    let mut runtime = Runtime::new();
    let function = runtime.execute("(function(){return 17;});", &mut NoHost).unwrap();
    let Value::Function(id) = function else { panic!("export") };
    assert!(runtime.exported_function_roots.contains(&id));
    assert!(runtime.mark_persistent_functions(&[], true).unwrap().functions[id]);
    assert!(!runtime.mark_persistent_functions(&[], false).unwrap().functions[id]);
    let before = (runtime.functions.len(), runtime.objects.len(), runtime.value_bytes, runtime.job_usage(), runtime.exported_function_roots.len());
    runtime.pin_exported_value(&function);
    runtime.pin_exported_value(&function.clone());
    let report = runtime.persistent_allocation_report();
    assert!(report.contains("No collection or slot reuse"), "{report}");
    assert_eq!((runtime.functions.len(), runtime.objects.len(), runtime.value_bytes, runtime.job_usage(), runtime.exported_function_roots.len()), before);
    let handler = runtime.compile_handler("return function(){return 23;};").unwrap();
    let returned = runtime.invoke(handler, &[], Value::Undefined, &mut NoHost).unwrap();
    let Value::Function(returned_id) = returned else { panic!("invoke export") };
    assert!(runtime.exported_function_roots.contains(&returned_id));
    assert_eq!(runtime.invoke(returned, &[], Value::Undefined, &mut NoHost).unwrap().to_number(), 23.0);
    let object = runtime.execute("(function(){var state=29;return {read:function(){return state;}};})();", &mut NoHost).unwrap();
    let Value::Object(object_id) = object else { panic!("object export") };
    let Value::Function(method_id) = *runtime.objects[object_id].properties["read"].value.as_value().unwrap() else { panic!("method") };
    assert!(runtime.exported_object_roots.contains(&object_id));
    assert!(runtime.mark_persistent_functions(&[], true).unwrap().functions[method_id]);
    assert!(!runtime.mark_persistent_functions(&[], false).unwrap().functions[method_id]);
    runtime.define_global("retained", object).unwrap();
    assert_eq!(runtime.execute("retained.read();", &mut NoHost).unwrap().to_number(), 29.0);
    let before = (runtime.functions.len(), runtime.exported_function_roots.clone());
    assert!(runtime.define_host_function("invalid name", 1, "unused").is_err());
    assert_eq!((runtime.functions.len(), runtime.exported_function_roots.clone()), before);
    assert!(runtime.mark_persistent_functions(&[], true).is_ok());
}

#[test]
fn image_data_reachability_follows_retained_view_and_its_backing_buffer() {
    let mut runtime = Runtime::for_test();
    let image = runtime.new_rgba_image_data(1, 1, |_| Ok(())).unwrap();
    let Value::Object(wrapper) = image else { panic!("ImageData wrapper") };
    let Some(super::binary_data::Data::ImageData(data)) = &runtime.objects[wrapper].binary else { panic!("ImageData record") };
    let view = data.view;
    let buffer = runtime.typed_view(view).unwrap().buffer;
    for roots in [&[][..], std::slice::from_ref(&image)] {
        let graph = runtime.mark_persistent_functions(roots, false).unwrap();
        for id in [wrapper, view, buffer] {
            assert_eq!(graph.objects[id], !roots.is_empty());
        }
    }
}

#[test]
fn reachability_snapshot_rejects_unregistered_transient_state_and_invalid_roots() {
    let mut runtime = Runtime::new();
    runtime.call_depth = 1;
    assert!(runtime.persistent_allocation_report().contains("unavailable"));
    runtime.call_depth = 0;
    runtime.eval_depth = 1;
    assert!(runtime.persistent_allocation_report().contains("unavailable"));
    runtime.eval_depth = 0;
    runtime.evaluation_frames = 1;
    assert!(runtime.persistent_allocation_report().contains("unavailable"));
    runtime.evaluation_frames = 0;
    runtime.evaluation_frame_slots = 1;
    assert!(runtime.persistent_allocation_report().contains("unavailable"));
    runtime.evaluation_frame_slots = 0;
    runtime.evaluation_argument_slots = 1;
    assert!(runtime.persistent_allocation_report().contains("unavailable"));
    runtime.evaluation_argument_slots = 0;
    runtime.active_array_joins.push(0);
    assert!(runtime.persistent_allocation_report().contains("unavailable"));
    runtime.active_array_joins.clear();
    runtime.exported_function_roots.insert(usize::MAX);
    let before = (runtime.functions.len(), runtime.objects.len(), runtime.bindings, runtime.value_bytes, runtime.job_usage());
    assert!(runtime.persistent_allocation_report().contains("snapshot rejected"));
    assert_eq!((runtime.functions.len(), runtime.objects.len(), runtime.bindings, runtime.value_bytes, runtime.job_usage()), before);
}

#[test]
fn host_validation_dictionary_and_failed_hoist_exports_remain_roots() {
    use std::cell::RefCell;
    struct Retain { mode: &'static str, held: RefCell<Vec<Value>> }
    impl Host for Retain {
        fn owns_window_property(&self, object: Option<u32>, name: &str) -> bool { object == Some(77) && name == "captured" }
        fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected get") }
        fn validate_set(&self, _: u32, _: &str, value: &Value) -> Result<(), (&'static str, String)> {
            self.held.borrow_mut().push(value.clone()); Err(("TypeError", "retained rejected value".into()))
        }
        fn set(&mut self, _: u32, _: &str, value: Value) -> Result<(), String> { self.held.borrow_mut().push(value); Err("retained rejected declaration".into()) }
        fn validate_call(&self, _: u32, _: &str, args: &[Value]) -> Result<(), (&'static str, String)> {
            if matches!(self.mode, "call" | "object") { self.held.borrow_mut().push(args[0].clone()); Err(("TypeError", "retained rejected argument".into())) } else { Ok(()) }
        }
        fn dictionary_argument(&self, _: u32, _: &str, _: &[Value]) -> Option<(usize, &'static [&'static str])> { (self.mode == "dictionary").then_some((0, &["callback"])) }
        fn call_with_dictionary(&mut self, _: u32, _: &str, _: &[Value], fields: Option<&[(&str, Value)]>) -> Result<Value, String> {
            self.held.borrow_mut().push(fields.unwrap()[0].1.clone()); Ok(Value::Undefined)
        }
        fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected call") }
    }
    for (mode, source) in [
        ("call", "try{native(function(){return 17;});}catch(e){}0;"),
        ("object", "try{native({read:function(){return 17;}});}catch(e){}0;"),
        ("set", "try{window.captured=function(){return 17;};}catch(e){}0;"),
        ("dictionary", "native({get callback(){return function(){return 17;};}});0;"),
        ("hoist", "function captured(){return 17;}"),
    ] {
        let mut runtime = Runtime::new();
        runtime.bind_browser_global(77).unwrap();
        runtime.define_global("window", Value::Host(77)).unwrap();
        runtime.define_host_function("native", 1, "retain").unwrap();
        let mut host = Retain { mode, held: RefCell::new(Vec::new()) };
        let result = runtime.execute(source, &mut host);
        if mode == "hoist" { assert!(result.unwrap_err().contains("retained rejected declaration")); } else { result.unwrap(); }
        let held = host.held.borrow();
        let id = match held[0] {
            Value::Function(id) => { assert!(runtime.exported_function_roots.contains(&id), "{mode}"); id }
            Value::Object(id) => {
                assert!(runtime.exported_object_roots.contains(&id));
                let Value::Function(method) = *runtime.objects[id].properties["read"].value.as_value().unwrap() else { panic!("method") };
                method
            }
            _ => panic!("export: {mode}"),
        };
        assert!(runtime.mark_persistent_functions(&[], true).unwrap().functions[id], "{mode}");
        assert!(!runtime.mark_persistent_functions(&[], false).unwrap().functions[id], "{mode}");
    }
}

#[test]
fn object_assignment_candidates_preserve_aliases_exports_and_constructor_cycles() {
    struct NoHost;
    impl Host for NoHost {
        fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected get") }
        fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected set") }
        fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected call") }
    }
    let mut runtime = Runtime::new();
    runtime.execute("var cell={};cell.read=function(){return 1;};var alias=cell.read;cell.read=function(){return 2;};var ordinary=function(){return 3;};(function(){return 4;})();var literal={read(){return 5;}};0;", &mut NoHost).unwrap();
    assert_eq!(runtime.object_assigned_closures.len(), 2);
    let candidates: Vec<_> = runtime.object_assigned_closures.iter().copied().collect();
    let graph = runtime.mark_root_graph(&[], true, true).unwrap();
    assert!(candidates.iter().all(|&id| graph.functions[id]));
    runtime.execute("alias=null;cell.read=null;0;", &mut NoHost).unwrap();
    let graph = runtime.mark_root_graph(&[], true, true).unwrap();
    assert!(candidates.iter().all(|&id| !graph.functions[id]));
    // Automatic prototype.constructor backlinks did not tag the other functions.
    for (id, function) in runtime.functions.handles() {
        if matches!(function, Function::Script { .. }) && !runtime.object_assigned_closures.contains(&id) { assert!(graph.functions[id]); }
    }

    runtime.execute("cell.read=function(){return 17;};0;", &mut NoHost).unwrap();
    let exported = runtime.execute("cell.read;", &mut NoHost).unwrap();
    let Value::Function(id) = exported else { panic!("export") };
    runtime.execute("cell.read=null;0;", &mut NoHost).unwrap();
    assert!(!runtime.mark_root_graph(&[], false, true).unwrap().functions[id]);
    assert!(runtime.mark_root_graph(&[], true, true).unwrap().functions[id]);
    assert_eq!(runtime.invoke(exported, &[], Value::Undefined, &mut NoHost).unwrap().to_number(), 17.0);
}

#[test]
fn candidate_tagging_observes_successful_writes_without_reconverting_keys_or_replaying_setters() {
    struct NoHost;
    impl Host for NoHost {
        fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected get") }
        fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected set") }
        fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected call") }
    }
    let mut runtime = Runtime::new();
    runtime.execute("var conversions=0,sets=0,escaped=null;var target={set value(f){sets++;escaped=f;}};var key={toString(){conversions++;return 'value';}};target[key]=function(){return 17;};if(conversions!==1||sets!==1||escaped()!==17)throw 'key/set order';0;", &mut NoHost).unwrap();
    assert_eq!(runtime.object_assigned_closures.len(), 1);
    let id = *runtime.object_assigned_closures.iter().next().unwrap();
    assert!(runtime.mark_root_graph(&[], true, true).unwrap().functions[id]);
    runtime.execute("escaped=null;0;", &mut NoHost).unwrap();
    assert!(!runtime.mark_root_graph(&[], true, true).unwrap().functions[id]);
    runtime.execute("var rejected={set value(f){throw 23;}};try{rejected.value=function(){return 99;};throw 'missing';}catch(e){if(e!==23)throw e;}0;", &mut NoHost).unwrap();
    assert_eq!(runtime.object_assigned_closures.len(), 1);
    runtime.execute("var symbol=Symbol('slot'),holder={};holder[symbol]=function(){return 31;};if(holder[symbol]()!==31)throw 'symbol';0;", &mut NoHost).unwrap();
    assert_eq!(runtime.object_assigned_closures.len(), 2);
}

#[test]
fn proxy_error_endpoint_record_edges_retain_error_targets_handlers_and_callbacks(){
    struct NoHost;
    impl Host for NoHost {
        fn get(&mut self, _: u32, _: &str) -> Result<Value,String> { panic!("unexpected native read") }
        fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(),String> { panic!("unexpected native write") }
        fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value,String> { panic!("unexpected native call") }
    }
    let mut r=Runtime::for_capacity_test();r.execute("var target=new Error(),handler=new TypeError(),proxy;target.callback=function(){return 71;};handler.get=function(){return 73;};",&mut NoHost).unwrap();let target=r.environment(r.global_environment).bindings["target"].value.clone().unwrap();let handler=r.environment(r.global_environment).bindings["handler"].value.clone().unwrap();let (Value::Object(t),Value::Object(h))=(&target,&handler)else{panic!("endpoints")};let t=*t;let h=*h;let Value::Function(callback)=r.get_property_with_host(t,"callback",&mut NoHost).unwrap()else{panic!("callback")};let Value::Function(trap)=r.get_property_with_host(h,"get",&mut NoHost).unwrap()else{panic!("trap")};let proxy=r.new_ordinary_proxy(&target,&handler).unwrap();let Value::Object(p)=proxy else{panic!("proxy")};assert_eq!(r.objects[p].proxy,Some(proxy_objects::ProxyData::Live{target:t,handler:h}));assert!(!r.objects[p].error_data&&r.objects[t].error_data&&r.objects[h].error_data);r.store_binding(r.global_environment,"proxy",proxy,false).unwrap();r.execute("target=null;handler=null;",&mut NoHost).unwrap();for graph in [r.mark_root_graph(&[],true,true).unwrap(),r.mark_scope_candidate_comparison(true).unwrap(),r.mark_persistent_functions(&[],true).unwrap()]{assert!(graph.objects[p]&&graph.objects[t]&&graph.objects[h]);assert!(graph.functions[callback]&&graph.functions[trap]);}r.execute("if(proxy.anything!==73||Error.isError(proxy))throw 'retained proxy';",&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}

#[test]
fn proxy_revocable_graph_edges_and_active_operation_roots_survive_then_sever(){
    struct NoHost;
    impl Host for NoHost{
        fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
        fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
        fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
    }
    let mut r=Runtime::for_capacity_test();
    r.execute("var target={callback:function(){return 7;}},handler={get:function(){return 9;}},pair=Proxy.revocable(target,handler),hold=pair.revoke;0;",&mut NoHost).unwrap();
    let Value::Object(t)=r.binding_value(r.global_environment,"target").unwrap()else{panic!("target")};
    let Value::Object(h)=r.binding_value(r.global_environment,"handler").unwrap()else{panic!("handler")};
    let Value::Object(pair)=r.binding_value(r.global_environment,"pair").unwrap()else{panic!("pair")};
    let Value::Object(p)=r.get_property_with_host(pair,"proxy",&mut NoHost).unwrap()else{panic!("proxy")};
    let Value::Function(revoke)=r.binding_value(r.global_environment,"hold").unwrap()else{panic!("revoke")};
    r.execute("target=null;handler=null;pair=null;0;",&mut NoHost).unwrap();
    let graph=r.mark_persistent_functions(&[],false).unwrap();assert!(graph.objects[p]&&graph.objects[t]&&graph.objects[h]);
    r.with_proxy_operation(p,&Value::Undefined,None,|r,target,handler|{
        assert_eq!((target,handler),(t,h));
        r.revoke_ordinary_proxy(revoke,Some(p))?;
        let graph=r.mark_audited_active_roots(false).map_err(Fault::new)?;
        assert!(graph.objects[p]&&graph.objects[t]&&graph.objects[h],"suspended inputs stay rooted after revocation");
        Ok(())
    }).unwrap();
    assert_eq!(r.objects[p].proxy,Some(proxy_objects::ProxyData::Revoked));
    assert!(matches!(r.functions[revoke],Function::Native(Builtin::ProxyRevoke(None))));
    let graph=r.mark_persistent_functions(&[],false).unwrap();
    assert!(!graph.objects[p]&&!graph.objects[t]&&!graph.objects[h],"cleared private links do not keep old endpoints in the persistent graph");
    assert!(r.transient_registration_is_empty());
}

#[cfg(test)]
#[path = "array_map_filter_nonarray_tests.rs"]
mod array_map_filter_nonarray_tests;

#[cfg(test)]
#[path = "array_reduce_nonarray_tests.rs"]
mod array_reduce_nonarray_tests;

#[cfg(test)]
#[path = "array_map_filter_native_tests.rs"]
mod array_map_filter_native_tests;

#[cfg(test)]
#[path = "array_reduce_native_tests.rs"]
mod array_reduce_native_tests;

#[cfg(test)]
#[path = "array_push_pop_native_tests.rs"]
mod array_push_pop_native_tests;

#[cfg(test)]
#[path = "array_shift_unshift_native_tests.rs"]
mod array_shift_unshift_native_tests;
