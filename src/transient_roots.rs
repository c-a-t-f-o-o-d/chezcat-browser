//! ID-only registrations for suspended interpreter state and audited call entries.
#[cfg(test)]
use super::{MAX_ARGUMENTS, MAX_CALL_DEPTH, MAX_EVAL_DEPTH, MAX_EVALUATION_ARGUMENT_SLOTS,
    MAX_EVALUATION_FRAME_SLOTS};
use super::{Control, Exception, Fault, Reference, Runtime, Value};
use super::function_reachability::Edge;

#[cfg(test)]
const MAX_ROOT_REFERENCES: usize = 4 * MAX_EVALUATION_FRAME_SLOTS
    + MAX_EVALUATION_ARGUMENT_SLOTS + MAX_CALL_DEPTH * (MAX_ARGUMENTS + 4)
    + 4 * MAX_EVAL_DEPTH;

#[cfg(test)]
thread_local! {
    /// Collect before every new object of this thread, so that an object that
    /// native code holds without a root is found.
    pub(super) static COLLECT_FOR_EVERY_OBJECT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[derive(Default)]
pub(super) struct State {
    #[cfg(test)]
    pub(super) script_input_observer: Option<fn(&Runtime, usize, &[Value], &Value)>,
    #[cfg(test)]
    pub(super) disable_empty_loop_fast_path: bool,
    #[cfg(test)]
    pub(super) disable_if_statement_tail: bool,
    #[cfg(test)]
    pub(super) disable_function_literal_collection: bool,
    pub(super) roots: Vec<Edge>,
    /// Objects with this creation number or a later one are kept.
    pub(super) held_from: Option<u64>,
    /// Set while code of the page runs inside of native code that may hold any
    /// value without a root. Objects with a lower creation number are kept, with
    /// all that they reach, and no function or scope is freed.
    pub(super) floor: Option<u64>,
    /// The joins of arrays that were active at the floor.
    pub(super) outer_joins: usize,
    outer: Vec<Outer>,
    pub(super) evaluation_frames: usize,
    pub(super) frame_slots: usize,
    pub(super) argument_slots: usize,
    pub(super) inhibited: usize,
    pub(super) calls: usize,
    pub(super) call_scopes: usize,
    pub(super) completion_scopes: usize,
    pub(super) script_entries: usize,
    pub(super) uninhibited_script_entries: usize,
    pub(super) owned_call_depth: usize,
    pub(super) owned_eval_depth: usize,
    pub(super) active_job_registrations: usize,
    pub(super) outer_helper: &'static str,
    pub(super) outer_native: Option<usize>,
    pub(super) snapshots: usize,
    pub(super) peak: usize,
}

#[derive(Clone, Copy)]
pub(super) struct Marker {
    length: usize,
    evaluation_frames: usize,
    frame_slots: usize,
    argument_slots: usize,
    inhibited: usize,
    calls: usize,
}

#[derive(Clone, Copy)]
// Pure root scopes do not own evaluator/call counters. Keep their token small:
// statement recursion must retain the existing one-MiB native-stack boundary.
pub(super) struct RootMarker(usize);

/// The start of a hold on new objects, for `release_hold`.
#[must_use]
pub(super) struct Hold { outer: Option<u64>, roots: RootMarker }

/// The state of the native code around code of the page.
struct Outer {
    held_from: Option<u64>,
    floor: Option<u64>,
    joins: usize,
    evaluation_frames: usize,
    frame_slots: usize,
    argument_slots: usize,
    inhibited: usize,
    call_depth: usize,
    eval_depth: usize,
    helper: &'static str,
    native: Option<usize>,
}

impl Runtime {
    /// Code of the page starts. Inside of native code, what exists now can be in
    /// a variable of that code, so it is kept until the code of the page ends.
    /// What the code of the page creates and drops can be freed. The answer is
    /// for `page_code_ends`.
    pub(super) fn page_code_starts(&mut self) -> bool {
        let inside_native = self.needs_floor();
        if inside_native { self.set_floor(); }
        inside_native
    }

    /// The state goes to a list, so that calls that go deep keep small frames.
    #[inline(never)]
    fn set_floor(&mut self) {
        let state = &mut self.transient_roots;
        state.outer.push(Outer { held_from: state.held_from.take(), floor: state.floor, joins: state.outer_joins,
            evaluation_frames: state.evaluation_frames, frame_slots: state.frame_slots, argument_slots: state.argument_slots,
            inhibited: state.inhibited, call_depth: state.owned_call_depth, eval_depth: state.owned_eval_depth,
            helper: state.outer_helper, native: state.outer_native.take() });
        state.floor = Some(self.objects.created());
        state.outer_joins = self.active_array_joins.len();
        state.evaluation_frames = self.evaluation_frames;
        state.frame_slots = self.evaluation_frame_slots;
        state.argument_slots = self.evaluation_argument_slots;
        state.inhibited = 0;
        state.owned_call_depth = self.call_depth;
        state.owned_eval_depth = self.eval_depth;
        state.outer_helper = "";
    }

    #[inline(never)]
    pub(super) fn page_code_ends(&mut self, inside_native: bool) {
        if !inside_native { return; }
        let state = &mut self.transient_roots;
        let outer = state.outer.pop().expect("code of the page inside of native code");
        state.held_from = outer.held_from;
        state.floor = outer.floor;
        state.outer_joins = outer.joins;
        state.evaluation_frames = outer.evaluation_frames;
        state.frame_slots = outer.frame_slots;
        state.argument_slots = outer.argument_slots;
        state.inhibited = outer.inhibited;
        state.owned_call_depth = outer.call_depth;
        state.owned_eval_depth = outer.eval_depth;
        state.outer_helper = outer.helper;
        state.outer_native = outer.native;
    }

    /// A call of the page from the loop of a native function whose own call has
    /// published its inputs, and that has published everything else that it
    /// keeps across the call. Then nothing of the loop needs the floor, and
    /// what earlier calls have dropped can be freed. Other native code around
    /// it still gets one. `levels` is how many call levels the native function
    /// has counted for itself.
    pub(super) fn call_from_loop(&mut self, levels: usize, function: Value, args: &[Value], this: Value,
        host: &mut dyn super::Host) -> Result<Value, Fault> {
        let inhibited = self.transient_roots.inhibited;
        self.transient_roots.inhibited = inhibited.saturating_sub(1);
        self.transient_roots.owned_call_depth += levels;
        let result = self.call_value(function, args, this, host);
        self.transient_roots.owned_call_depth -= levels;
        self.transient_roots.inhibited = inhibited;
        result
    }

    fn environment_index_bytes(&self) -> usize {
        self.environment_root_objects.as_ref()
            .map_or(0, |words| words.capacity().saturating_mul(size_of::<usize>()))
    }

    pub(super) fn mark_environment_root_object(&mut self, id: usize) {
        debug_assert!(self.objects.get(id).is_some());
        // The index is by slot. Its objects are looked up when it is read.
        let id = super::script_heap::slot(id);
        let index = id / usize::BITS as usize;
        let Some(words) = &self.environment_root_objects else { return };
        if index >= words.capacity() {
            // The index is optional. Allocation failure must not leave a
            // partially initialized object or change the set of live roots.
            let occupied = self.transient_roots.roots.capacity().saturating_mul(size_of::<Edge>())
                .saturating_add(self.expression_storage_bytes())
                .saturating_add(self.evaluation_argument_slots.saturating_mul(size_of::<Value>()));
            let limit = self.limits.heap.retained_values.saturating_sub(occupied) / size_of::<usize>();
            let target = (index + 1).max(words.capacity().saturating_mul(2)).min(limit);
            let words = self.environment_root_objects.as_mut().unwrap();
            if target <= index || words.try_reserve_exact(target - words.len()).is_err()
                || words.capacity() > limit
            {
                self.environment_root_objects = None;
                return;
            }
        }
        let words = self.environment_root_objects.as_mut().unwrap();
        if words.len() <= index { words.resize(index + 1, 0); }
        words[index] |= 1usize << (id % usize::BITS as usize);
    }

    pub(super) fn visit_environment_root_objects(&self, mut visit: impl FnMut(&super::Object)) {
        let Some(words) = &self.environment_root_objects else {
            self.objects.iter().for_each(visit);
            return;
        };
        // Rollback can truncate the object table. Recycled slots can also
        // change kind. Inspect only current slots and always read live fields.
        for (index, &word) in words.iter().enumerate() {
            let mut mask = word;
            while mask != 0 {
                let id = index * usize::BITS as usize + mask.trailing_zeros() as usize;
                if id >= self.objects.len() { return; }
                if let Some(object) = self.objects.get(self.objects.handle_at(id)) { visit(object); }
                mask &= mask - 1;
            }
        }
    }

    pub(super) fn root_storage_bytes(&self) -> usize {
        self.transient_roots.roots.capacity().saturating_mul(size_of::<Edge>())
            .saturating_add(self.environment_index_bytes())
    }

    pub(super) fn argument_scratch_limit(&self) -> Result<usize, Fault> {
        #[cfg(test)]
        if let Some(limit) = self.limits.test_call_depth {
            return self.limits.capacity.arguments.checked_mul(limit + 1)
                .map(|limit| limit.max(MAX_EVALUATION_ARGUMENT_SLOTS))
                .ok_or_else(|| Fault::new("Argument scratch policy arithmetic overflow."));
        }
        let other_bytes = self.root_storage_bytes().saturating_add(self.expression_storage_bytes());
        Ok(self.limits.heap.retained_values.saturating_sub(other_bytes) / size_of::<Value>())
    }

    fn root_reference_limit(&self) -> Result<usize, Fault> {
        #[cfg(test)]
        if let Some(limit) = self.limits.test_call_depth {
            let arguments = self.limits.capacity.arguments.checked_add(4)
                .and_then(|n| n.checked_mul(limit))
                .ok_or_else(|| Fault::new("Transient root policy arithmetic overflow."))?;
            return self.argument_scratch_limit()?.checked_add(arguments)
                .and_then(|n| n.checked_add(4 * MAX_EVALUATION_FRAME_SLOTS + 4 * MAX_EVAL_DEPTH))
                .ok_or_else(|| Fault::new("Transient root policy arithmetic overflow."));
        }
        let argument_bytes = self.evaluation_argument_slots.saturating_mul(size_of::<Value>());
        let other_bytes = argument_bytes.saturating_add(self.expression_storage_bytes())
            .saturating_add(self.environment_index_bytes());
        Ok(self.limits.heap.retained_values.saturating_sub(other_bytes) / size_of::<Edge>())
    }

    pub(super) fn inhibition_diagnostic(&self) -> String {
        let native = self.transient_roots.outer_native.and_then(|id| {
            if !matches!(self.functions.get(id), Some(super::Function::Native(_))) { return None; }
            self.function_initial_names.get(id)?.as_deref()
        });
        format!("outer-inhibited-helper={:?}; outer-native-intrinsic={:.32}",
            self.transient_roots.outer_helper, native.unwrap_or("none"))
    }

    pub(super) fn root_marker(&self) -> RootMarker { RootMarker(self.transient_roots.roots.len()) }

    pub(super) fn restore_root_marker(&mut self, marker: RootMarker) {
        self.transient_roots.roots.truncate(marker.0);
        self.release_unused_root_storage();
    }

    /// Keep every object that `action` creates until it returns. This is for
    /// native work that builds several objects before one of them is reachable.
    /// It must not run author code, which can create any number of objects.
    pub(super) fn hold_new_objects<T>(&mut self, action: impl FnOnce(&mut Self) -> T) -> T {
        let hold = self.hold_from_here();
        let result = action(self);
        self.release_hold(hold);
        result
    }

    /// The same for work that is not one closure. What the work has registered
    /// as roots ends with the hold. Values that are older than the hold and that
    /// nothing else keeps have to be registered.
    pub(super) fn hold_from_here(&mut self) -> Hold {
        let hold = Hold { outer: self.transient_roots.held_from, roots: self.root_marker() };
        self.transient_roots.held_from = hold.outer.or(Some(self.objects.created()));
        hold
    }

    pub(super) fn release_hold(&mut self, hold: Hold) {
        self.transient_roots.held_from = hold.outer;
        self.restore_root_marker(hold.roots);
    }

    /// Collect because a new object needs a slot.
    #[inline(never)]
    pub(super) fn collect_for_new_object(&mut self, slots: usize) -> Result<(), Fault> {
        self.collect_plain_object_candidates_for_slots(slots)
    }

    /// A collection that leaves the budget and the schedule of the job alone.
    #[cfg(test)]
    pub(super) fn collect_in_test(&mut self) -> Result<(), Fault> {
        let kept = (self.steps, self.next_object_collection_at_bytes, self.next_object_identity_collection_at);
        self.steps = usize::MAX / 4;
        let result = self.collect_for_new_object(usize::MAX);
        (self.steps, self.next_object_collection_at_bytes, self.next_object_identity_collection_at) = kept;
        result
    }

    pub(super) fn transient_marker(&self) -> Marker {
        let state = &self.transient_roots;
        Marker { length: state.roots.len(), evaluation_frames: state.evaluation_frames,
            frame_slots: state.frame_slots, argument_slots: state.argument_slots, inhibited: state.inhibited, calls: state.calls }
    }

    pub(super) fn inhibit_transient_collection(&mut self) -> Marker {
        self.inhibit_transient_collection_for("unclassified-helper")
    }

    pub(super) fn inhibit_transient_collection_for(&mut self, helper: &'static str) -> Marker {
        let marker = self.transient_marker();
        if self.transient_roots.inhibited == 0 { self.transient_roots.outer_helper = helper; }
        self.transient_roots.inhibited += 1;
        marker
    }

    pub(super) fn restore_transient_marker(&mut self, marker: Marker) {
        let state = &mut self.transient_roots;
        state.roots.truncate(marker.length);
        state.evaluation_frames = marker.evaluation_frames;
        state.frame_slots = marker.frame_slots;
        state.argument_slots = marker.argument_slots;
        state.inhibited = marker.inhibited;
        if state.inhibited == 0 { state.outer_helper = ""; state.outer_native = None; }
        state.calls = marker.calls;
        self.release_unused_root_storage();
    }

    /// Takes back the newest root of an environment whose scope has ended.
    pub(super) fn forget_environment_root(&mut self, id: usize) {
        let roots = &mut self.transient_roots.roots;
        if let Some(index) = roots.iter().rposition(|root| matches!(root, Edge::Environment(other) if *other == id)) { roots.remove(index); }
    }

    fn release_unused_root_storage(&mut self) {
        let roots = &mut self.transient_roots.roots;
        // Large callback snapshots should release unused capacity when their
        // roots unwind so that a later driver can use the shared byte budget.
        if roots.capacity() > roots.len().saturating_mul(2).max(256) {
            roots.shrink_to(roots.len().max(64));
        }
    }

    pub(super) fn finish_transient_inhibition(&mut self, marker: Marker) {
        // Parameter preparation publishes new environment roots while inhibited.
        // Retain those roots until the body finishes, restoring only inhibition.
        self.transient_roots.inhibited = marker.inhibited;
        if marker.inhibited == 0 { self.transient_roots.outer_helper = ""; self.transient_roots.outer_native = None; }
    }

    pub(super) fn push_transient_value(&mut self, value: &Value) -> Result<(), Fault> {
        match value { Value::Object(id) => self.push_transient_root(Edge::Object(*id)),
            Value::Function(id) => self.push_transient_root(Edge::Function(*id)), _ => Ok(()) }
    }

    pub(super) fn push_transient_reference(&mut self, reference: &Reference) -> Result<(), Fault> {
        let mut rooted = Ok(());
        Edge::reference(reference, &mut |edge| {
            if rooted.is_ok() {
                rooted = self.push_transient_root(edge);
            }
        });
        rooted
    }

    pub(super) fn push_completion_roots(&mut self, completion: &Result<Control, Fault>) -> Result<(), Fault> {
        let value = match completion {
            Ok(Control::Normal(value) | Control::Break(_, value) | Control::Continue(_, value)) => value.as_ref(),
            Ok(Control::Return(value)) => Some(value),
            Err(error) => match error.exception.as_deref() { Some(Exception::Value(value)) => Some(value), _ => None },
        };
        if let Some(value) = value { self.push_transient_value(value)?; }
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn with_statement_roots<T>(&mut self, environment: usize, this: &Value,
        previous: Option<&Value>, action: impl FnOnce(&mut Self) -> Result<T, Fault>) -> Result<T, Fault> {
        let marker = self.publish_statement_inputs(environment, this, previous)?;
        let result = action(self);
        self.restore_root_marker(marker);
        result
    }

    // Nested markers only truncate roots added after their own entry. Borrow
    // the exact live suffix until return, including any arena-backed receiver.
    pub(super) fn has_context_roots(&self, environment: usize, this: &Value) -> bool {
        match (self.transient_roots.roots.as_slice(), this) {
            ([.., Edge::Environment(e), Edge::Object(id)], Value::Object(want)) => *e == environment && id == want,
            ([.., Edge::Environment(e), Edge::Function(id)], Value::Function(want)) => *e == environment && id == want,
            (_, Value::Object(_) | Value::Function(_)) => false,
            ([.., Edge::Environment(e)], _) => *e == environment,
            _ => false,
        }
    }

    #[inline(never)]
    pub(super) fn publish_statement_inputs(&mut self, environment: usize, this: &Value,
        previous: Option<&Value>) -> Result<RootMarker, Fault> {
        if !matches!(previous, Some(Value::Object(_) | Value::Function(_)))
            && self.has_context_roots(environment, this) {
            self.transient_roots.completion_scopes = self.transient_roots.completion_scopes.saturating_add(1);
            return Ok(self.root_marker());
        }
        self.publish_statement_inputs_slow(environment, this, previous)
    }

    #[inline(never)]
    fn publish_statement_inputs_slow(&mut self, environment: usize, this: &Value,
        previous: Option<&Value>) -> Result<RootMarker, Fault> {
        let marker = self.root_marker();
        let result = (|| {
            self.push_transient_root(Edge::Environment(environment))?;
            self.push_transient_value(this)?;
            if let Some(value) = previous { self.push_transient_value(value)?; }
            self.transient_roots.completion_scopes = self.transient_roots.completion_scopes.saturating_add(1);
            Ok(())
        })();
        if let Err(error) = result { self.restore_root_marker(marker); return Err(error); }
        Ok(marker)
    }

    pub(super) fn publish_call_inputs(&mut self, function: &Value, this: &Value, args: &[Value]) -> Result<Marker, Fault> {
        let marker = self.transient_marker();
        let result = (|| {
            self.push_transient_value(function)?;
            self.push_transient_value(this)?;
            if args.len() <= self.limits.capacity.arguments {
                for value in args { self.push_transient_value(value)?; }
            } else {
                // Preserve the original dispatch's argument-limit validation.
                self.inhibit_transient_collection_for("oversized-call-inputs");
            }
            self.transient_roots.calls += 1;
            self.transient_roots.call_scopes = self.transient_roots.call_scopes.saturating_add(1);
            Ok(())
        })();
        if let Err(error) = result { self.restore_transient_marker(marker); return Err(error); }
        Ok(marker)
    }

    pub(super) fn push_transient_root(&mut self, edge: Edge) -> Result<(), Fault> {
        let limit = self.root_reference_limit()?;
        let roots = &mut self.transient_roots.roots;
        if roots.len() >= limit { return Err(Fault::new("Transient root-reference limit reached.")); }
        if roots.len() == roots.capacity() {
            let additional = roots.capacity().max(8).min(limit - roots.len());
            roots.try_reserve_exact(additional).map_err(|_| Fault::new("Unable to allocate bounded transient-root scratch."))?;
        }
        roots.push(edge);
        self.transient_roots.peak = self.transient_roots.peak.max(roots.len());
        Ok(())
    }

    pub(super) fn transient_registration_is_empty(&self) -> bool {
        let state = &self.transient_roots;
        state.roots.is_empty() && state.held_from.is_none() && state.floor.is_none() && state.evaluation_frames == 0 && state.frame_slots == 0
            && state.argument_slots == 0 && state.inhibited == 0 && state.calls == 0
            && state.owned_call_depth == 0 && state.owned_eval_depth == 0 && state.active_job_registrations == 0
            && state.outer_helper.is_empty() && state.outer_native.is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct EvalHost;
    impl super::super::Host for EvalHost {
        fn allow_eval(&mut self) -> Result<bool, String> { Ok(true) }
        fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { Err("unexpected get".into()) }
        fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { Err("unexpected set".into()) }
        fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { Ok(Value::Undefined) }
        fn dictionary_argument(&self, _: u32, _: &str, _: &[Value]) -> Option<(usize, &'static [&'static str])> { Some((0, &["first", "second"])) }
        fn call_with_dictionary(&mut self, _: u32, _: &str, _: &[Value], fields: Option<&[(&str, Value)]>) -> Result<Value, String> {
            let fields = fields.expect("dictionary fields");
            assert!(matches!(fields[0], ("first", Value::Function(_))));
            assert!(matches!(fields[1], ("second", Value::Object(_))));
            Ok(Value::Undefined)
        }
    }

    #[test]
    fn empty_true_loops_match_original_steps_zero_byte_copy_calls_and_fault_positions() {
        fn run(source: &str, original_path: bool, steps: usize, depth: usize, frames: usize, expired: bool)
            -> (String, String, (usize, usize, usize), String) {
            let mut runtime = Runtime::for_test();
            let program = runtime.register_program(source, false).unwrap();
            runtime.begin_job();
            runtime.transient_roots.disable_empty_loop_fast_path = original_path;
            runtime.steps = steps;
            runtime.eval_depth = depth;
            runtime.evaluation_frames = frames;
            if expired { runtime.job_deadline = std::time::Instant::now() - std::time::Duration::from_secs(1); }
            let error = runtime.while_statement(&program, program.body[0], 0, &Value::Undefined, &mut EvalHost).err().unwrap();
            let usage = runtime.job_usage();
            assert_eq!(runtime.eval_depth, depth);
            assert_eq!(runtime.evaluation_frames, frames);
            assert!(runtime.transient_registration_is_empty());
            // Force a work snapshot after the loop error to compare even the
            // original zero-byte accepted-copy call count, not just its bytes.
            assert!(runtime.work_as(runtime.copy_bytes + 1, super::super::WorkKind::Other).is_err());
            (error.message, format!("{:?}", error.location), usage, runtime.string_work_failure_report().unwrap())
        }
        for source in ["while(true);", "do;while(true);"] {
            for steps in 0..18 {
                assert_eq!(run(source, false, steps, 0, 0, false), run(source, true, steps, 0, 0, false), "{source}: steps={steps}");
            }
            for (depth, frames, expired) in [
                (super::super::MAX_EVAL_DEPTH, 0, false),
                (0, super::super::MAX_EVALUATION_FRAMES, false),
                (0, 0, true),
            ] {
                assert_eq!(run(source, false, 256, depth, frames, expired), run(source, true, 256, depth, frames, expired), "{source}: depth={depth}, frames={frames}, expired={expired}");
            }
        }
    }

    #[test]
    fn completion_roots_cover_all_control_and_throw_variants_and_restore_after_failure() {
        let mut runtime = Runtime::for_capacity_test();
        for completion in [
            Ok(Control::Normal(Some(Value::Object(1)))), Ok(Control::Return(Value::Object(1))),
            Ok(Control::Break(0, Some(Value::Object(1)))), Ok(Control::Continue(0, Some(Value::Object(1)))),
            Err(Fault::thrown(Value::Object(1))),
        ] {
            let marker = runtime.transient_marker();
            runtime.push_completion_roots(&completion).unwrap();
            assert!(matches!(runtime.transient_roots.roots.as_slice(), [Edge::Object(1)]));
            runtime.restore_transient_marker(marker);
        }
        for completion in [Ok(Control::Normal(None)), Err(Fault::new("fatal")), Err(Fault::exception("TypeError", "lazy"))] {
            runtime.push_completion_roots(&completion).unwrap();
            assert!(runtime.transient_registration_is_empty());
        }
        let receiver = Value::Object(2);
        let previous = Value::Function(3);
        let result: Result<(), Fault> = runtime.with_statement_roots(0, &receiver, Some(&previous), |runtime| {
            assert!(matches!(runtime.transient_roots.roots.as_slice(), [Edge::Environment(0), Edge::Object(2), Edge::Function(3)]));
            Err(Fault::new("nested failure"))
        });
        assert_eq!(result.unwrap_err().message, "nested failure");
        assert!(runtime.transient_registration_is_empty());
        let outer = runtime.publish_statement_inputs(0, &Value::Host(7), None).unwrap();
        let before = (runtime.transient_roots.roots.len(), runtime.job_usage(), runtime.value_bytes);
        let inner = runtime.publish_statement_inputs(0, &Value::Host(7), Some(&Value::Number(9.0))).unwrap();
        assert_eq!((runtime.transient_roots.roots.len(), runtime.job_usage(), runtime.value_bytes), before);
        runtime.restore_root_marker(inner);
        assert!(matches!(runtime.transient_roots.roots.as_slice(), [Edge::Environment(0)]));
        runtime.restore_root_marker(outer);
        assert!(runtime.transient_registration_is_empty());
    }

    #[test]
    fn statement_and_loop_completions_replace_roots_and_finally_preserves_values() {
        let mut runtime = Runtime::for_capacity_test();
        let source = r#"
function item(n){return {read:function(){return n;}};}function cleanup(){return 0;}
var fromList=eval('item(1);var ignored=cleanup();');if(fromList.read()!==1)throw 'list';
function returning(){try{return item(2);}finally{cleanup();}}if(returning().read()!==2)throw 'return';
try{try{throw item(3);}finally{cleanup();}}catch(e){if(e.read()!==3)throw 'throw';}
try{throw {part:item(4)};}catch({part:p}){if(p.read()!==4)throw 'catch pattern';}
var payload={},n=0;while(n++<2000){payload;}do{payload;}while(n++<4000);
for(var i=0;i<2000;i++){payload;}for(let j=0;j<20;j++){payload;}
var choice=item(5);switch(choice){case (cleanup(),choice):if(choice.read()!==5)throw 'switch';break;default:throw 'selection';}
'ok';
"#;
        assert_eq!(runtime.execute(source, &mut EvalHost).unwrap().to_text(), "ok");
        assert!(runtime.transient_roots.completion_scopes > 10_000);
        assert!(runtime.transient_roots.peak < 128, "root stack accumulated: {}", runtime.transient_roots.peak);
        assert!(runtime.transient_registration_is_empty());
        for source in [
            "try{throw {get part(){throw 9;}};}catch({part:p}){}",
            "try{throw 7;}finally{missing();}",
            "for(let i=0;i<2;i++){missing();}",
        ] {
            runtime.begin_job();
            assert!(runtime.execute(source, &mut EvalHost).is_err());
            assert!(runtime.transient_registration_is_empty(), "{source}");
        }
    }

    #[test]
    fn eval_registers_inputs_while_host_dictionary_and_legacy_apply_remain_inhibited() {
        let mut runtime = Runtime::for_capacity_test();
        let value = runtime.string_eval(&Value::String("function f(){return 7;}f();".into()), None, &mut EvalHost).unwrap();
        assert_eq!(value.to_number(), 7.0);
        assert!(runtime.transient_roots.script_entries > 0);
        assert_eq!(runtime.transient_roots.uninhibited_script_entries, 1);
        let dictionary = runtime.execute("({get first(){return function(){return 1;};},get second(){return {};}});", &mut EvalHost).unwrap();
        runtime.call_member(Value::Host(7), "consume", &[dictionary], &mut EvalHost).unwrap();
        assert_eq!(runtime.transient_roots.uninhibited_script_entries, 1);
        let function = runtime.execute("(function(x){return x;});", &mut EvalHost).unwrap();
        let array_like = runtime.execute("({length:1,get 0(){return 19;}});", &mut EvalHost).unwrap();
        let value = runtime.call_member(function.clone(), "apply", &[Value::Null, array_like], &mut EvalHost).unwrap();
        assert_eq!(value.to_number(), 19.0);
        assert_eq!(runtime.transient_roots.uninhibited_script_entries, 1);
        runtime.call_value(function, &[Value::Number(23.0)], Value::Null, &mut EvalHost).unwrap();
        assert_eq!(runtime.transient_roots.uninhibited_script_entries, 2);
        assert!(runtime.transient_registration_is_empty());
    }

    #[test]
    fn audited_forwarders_publish_fresh_getter_results_and_preserve_outer_inhibitors() {
        fn observe(runtime: &Runtime, function: usize, args: &[Value], this: &Value) {
            let roots = &runtime.transient_roots.roots;
            assert!(roots.iter().any(|edge| matches!(edge, Edge::Function(id) if *id == function)));
            for value in args.iter().chain(std::iter::once(this)) {
                match value {
                    Value::Object(id) => assert!(roots.iter().any(|edge| matches!(edge, Edge::Object(found) if found == id))),
                    Value::Function(id) => assert!(roots.iter().any(|edge| matches!(edge, Edge::Function(found) if found == id))),
                    _ => {}
                }
            }
            let name = &runtime.objects[runtime.function_properties[function]].properties["name"].value;
            match name {
                super::super::StoredValue::Value(Value::String(name)) if matches!(name.as_str(), "target" | "mapped") => assert_eq!(runtime.transient_roots.inhibited, 0, "{name}"),
                super::super::StoredValue::Value(Value::String(name)) if matches!(name.as_str(), "firstGetter" | "secondGetter") => assert!(runtime.transient_roots.floor.is_some(), "{name}"),
                _ => {}
            }
        }
        let mut runtime = Runtime::for_capacity_test();
        runtime.transient_roots.script_input_observer = Some(observe);
        assert_eq!(runtime.execute(r#"
function target(fn,obj){if(fn()!==17||obj.n!==23||this.tag!==41)throw 'forwarded values';return 7;}
var receiver={tag:41},list={length:2},order='';
Object.defineProperty(list,'0',{get:function firstGetter(){order+='a';return function(){return 17;};}});
Object.defineProperty(list,'1',{get:function secondGetter(){order+='b';return {n:23};}});
if(target.apply(receiver,list)!==7||order!=='ab')throw 'apply';
if(target.call(receiver,function(){return 17;},{n:23})!==7)throw 'call';
if(target.bind(receiver,function(){return 17;},{n:23})()!==7)throw 'bound';
if(Function.prototype.call.call(target,receiver,function(){return 17;},{n:23})!==7)throw 'borrowed call';
if(eval("'use strict';target.call(receiver,function(){return 17;},{n:23});")!==7)throw 'eval';
[1].map(function mapped(){return this;},receiver);
'ok';
"#, &mut EvalHost).unwrap().to_text(), "ok");
        assert!(runtime.transient_registration_is_empty());
        assert!(runtime.transient_roots.uninhibited_script_entries >= 10);
        let before = (runtime.transient_roots.roots.len(), runtime.transient_roots.calls,
            runtime.transient_roots.inhibited, runtime.transient_roots.evaluation_frames);
        let marker = runtime.inhibit_transient_collection();
        let guarded = (runtime.transient_roots.roots.len(), runtime.transient_roots.calls,
            runtime.transient_roots.inhibited, runtime.transient_roots.evaluation_frames);
        let result: Result<(), Fault> = runtime.with_statement_roots(0, &Value::Undefined, None, |_| Err(Fault::new("controlled")));
        assert!(result.is_err());
        assert_eq!((runtime.transient_roots.roots.len(), runtime.transient_roots.calls,
            runtime.transient_roots.inhibited, runtime.transient_roots.evaluation_frames), guarded);
        runtime.restore_transient_marker(marker);
        assert_eq!((runtime.transient_roots.roots.len(), runtime.transient_roots.calls,
            runtime.transient_roots.inhibited, runtime.transient_roots.evaluation_frames), before);
    }

    #[test]
    fn call_input_roots_include_callee_receiver_and_all_arguments_with_bounded_validation() {
        let mut runtime = Runtime::for_capacity_test();
        let receiver = Value::Object(runtime.new_object(None).unwrap());
        let argument = Value::Object(runtime.new_object(None).unwrap());
        let function = Value::Function(0);
        let before = (runtime.job_usage(), runtime.job_deadline, runtime.value_bytes);
        let marker = runtime.publish_call_inputs(&function, &receiver, &[argument.clone(), function.clone()]).unwrap();
        assert_eq!(runtime.transient_roots.calls, 1);
        for value in [&receiver, &argument] {
            let Value::Object(id) = value else { unreachable!() };
            assert!(runtime.transient_roots.roots.iter().any(|edge| matches!(edge, Edge::Object(found) if found == id)));
        }
        assert!(runtime.transient_roots.roots.iter().any(|edge| matches!(edge, Edge::Function(0))));
        runtime.restore_transient_marker(marker);
        assert!(runtime.transient_registration_is_empty());
        let oversized = vec![Value::Undefined; MAX_ARGUMENTS + 1];
        let marker = runtime.publish_call_inputs(&function, &receiver, &oversized).unwrap();
        assert!(runtime.transient_roots.inhibited > 0);
        runtime.restore_transient_marker(marker);
        assert_eq!((runtime.job_usage(), runtime.job_deadline, runtime.value_bytes), before);
    }

    #[test]
    fn calls_activations_and_construction_restore_roots_and_preserve_captured_receivers() {
        struct NoHost;
        impl super::super::Host for NoHost {
            fn allow_eval(&mut self) -> Result<bool, String> { Ok(true) }
            fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected get") }
            fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected set") }
            fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected call") }
        }
        let mut runtime = Runtime::for_capacity_test();
        runtime.execute("function factory(a=17,read=()=>a){var a=23;return read;}var saved=factory();if(saved()!==17)throw 'parameter capture';function receiver(){return ()=>this.valueOf();}var held=receiver.call(7);if(held()!==7)throw 'boxed receiver';function Box(x=31){this.x=x;}if(new Box().x!==31)throw 'constructor';var named=function self(n){return n?self(n-1):41;};if(named(3)!==41)throw 'private environment';0;", &mut NoHost).unwrap();
        assert!(runtime.transient_registration_is_empty());
        assert!(runtime.transient_roots.call_scopes > 0);
        for source in [
            "function bad(a=missing){}bad();",
            "function recursive(a=recursive()){}recursive();",
            "new (function(){throw 17;})();",
        ] {
            runtime.begin_job();
            assert!(runtime.execute(source, &mut NoHost).is_err());
            assert!(runtime.transient_registration_is_empty(), "{source}");
            assert!(!runtime.persistent_allocation_report().contains("unavailable"), "{source}");
        }
        runtime.begin_job();
        assert_eq!(runtime.execute("saved()+held();", &mut NoHost).unwrap().to_number(), 24.0);
    }

    #[test]
    fn transient_roots_reuse_only_live_environment_and_receiver_pairs() {
        let mut runtime = Runtime::for_capacity_test();
        for (receiver, other) in [(Value::Object(7), Value::Function(7)), (Value::Function(7), Value::Object(7))] {
            let outer = runtime.publish_statement_inputs(0, &receiver, None).unwrap();
            let nested = runtime.publish_statement_inputs(0, &receiver, Some(&Value::Number(2.0))).unwrap();
            assert_eq!(runtime.transient_roots.roots.len(), 2);
            assert!(!runtime.has_context_roots(1, &receiver));
            assert!(!runtime.has_context_roots(0, &other));
            assert!(!runtime.has_context_roots(0, &Value::Object(8)));
            let distinct = runtime.publish_statement_inputs(0, &other, Some(&receiver)).unwrap();
            assert_eq!(runtime.transient_roots.roots.len(), 5);
            runtime.restore_root_marker(distinct);
            let prior = runtime.publish_statement_inputs(0, &receiver, Some(&other)).unwrap();
            assert_eq!(runtime.transient_roots.roots.len(), 5);
            runtime.restore_root_marker(prior);
            runtime.restore_root_marker(nested);
            assert!(runtime.has_context_roots(0, &receiver));
            runtime.restore_root_marker(outer);
            assert!(runtime.transient_registration_is_empty());
        }
    }

    #[test]
    fn transient_root_bound_and_nested_markers_restore_without_refunding_work() {
        let mut runtime = Runtime::for_capacity_test();
        let before = (runtime.job_usage(), runtime.job_deadline, runtime.value_bytes);
        let outer = runtime.transient_marker();
        runtime.push_transient_root(Edge::Environment(0)).unwrap();
        let inner = runtime.inhibit_transient_collection();
        runtime.push_transient_root(Edge::Function(0)).unwrap();
        runtime.restore_transient_marker(inner);
        assert_eq!(runtime.transient_roots.roots.len(), 1);
        assert_eq!(runtime.transient_roots.inhibited, 0);
        for _ in 1..MAX_ROOT_REFERENCES { runtime.push_transient_root(Edge::Environment(0)).unwrap(); }
        assert!(runtime.push_transient_root(Edge::Environment(0)).unwrap_err().message.contains("root-reference limit"));
        runtime.restore_transient_marker(outer);
        assert!(runtime.transient_registration_is_empty());
        assert_eq!((runtime.job_usage(), runtime.job_deadline, runtime.value_bytes), before);
    }
}
