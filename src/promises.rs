//! Original Promise resolution and FIFO microtasks over the bounded interpreter.
//! The host performs checkpoints only after the JavaScript stack is empty.
//! Resource/capability faults remain fatal, never ordinary Promise rejections.
//! https://tc39.es/ecma262/#sec-promise-objects
//! https://html.spec.whatwg.org/multipage/webappapis.html#perform-a-microtask-checkpoint

use super::{
    Accessors, Builtin, ClassicErrorVisibility, Declaration, Exception, Fault, Function, Host, Ordinary, Runtime,
    Value, WorkKind,
};
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Instant;
use super::check_interrupt;
#[path = "async_promise_reactions.rs"]
mod async_reactions;
use async_reactions::Reaction;
use super::fetch_body_stream::{ControllerStep, IterationReaction as StreamIterationReaction};
use super::async_execution::Activation;

const MAX_DIAGNOSTICS: usize = 32;

pub(super) fn rejection_fault(value: Value, source: ClassicErrorVisibility) -> Fault {
    Fault::thrown(value).through_classic_source(source)
}

#[derive(Clone, Copy)]
pub(super) enum Op {
    Constructor,
    Resolve,
    Reject,
    Then,
    Catch,
    Finally,
    Species,
    QueueMicrotask,
    All,
    Race,
    AllSettled,
    Any,
    WithResolvers,
    AggregateError,
    Try,
}

impl Op {
    pub(super) fn arity(self) -> usize {
        match self {
            Self::Then | Self::AggregateError => 2,
            Self::Species | Self::WithResolvers => 0,
            _ => 1,
        }
    }
}

#[derive(Clone, Copy)]
struct TransformPromiseOwner {
    transform: usize,
    previous: Option<usize>,
    next: Option<usize>,
    producer: Option<usize>,
}

#[derive(Clone, Copy)]
struct TransformThen {
    producer: usize,
    fulfill: usize,
    reject: usize,
    owner: usize,
}

enum TransformObserverCleanup {
    Unqueued,
    Queued(Option<usize>),
}

pub(super) struct Data {
    state: State,
    reactions: Vec<Reaction>,
    handled: bool,
    defers_unpublished_rejection: bool,
    internal_stream_result: bool,
    stream_transform: Option<TransformPromiseOwner>,
    transform_observer_cleanup: TransformObserverCleanup,
    reported: bool,
    rejection_source: ClassicErrorVisibility,
    outstanding_rejection: bool,
}

#[derive(Clone, Copy)]
pub(crate) struct RejectionNotification {
    pub(crate) promise: usize,
    pub(crate) handled: bool,
    pub(crate) ends_task: bool,
    due: Instant,
}

impl RejectionNotification {
    pub(crate) fn name(self) -> &'static str {
        if self.handled { "rejectionhandled" } else { "unhandledrejection" }
    }
}

enum State {
    Pending,
    Fulfilled(Value),
    Rejected(Value),
}

/// A capability for one real Runtime-owned Promise. Neither JavaScript values
/// nor another Runtime can manufacture its native owner identity.
#[derive(Clone)]
pub(crate) struct NativePromise {
    object: usize,
    realm: Option<usize>,
    owner: Arc<()>,
}

pub(crate) enum NativePromiseOutcome {
    Fulfill,
    RejectDom { name: &'static str, message: String },
}

#[derive(Clone)]
struct Capability {
    promise: Value,
    resolve: Value,
    reject: Value,
}

struct ResolvingPair {
    promise: usize,
    used: bool,
    source_floor: Option<ClassicErrorVisibility>,
}

struct CapabilitySlot {
    resolve: Option<Value>,
    reject: Option<Value>,
}

#[derive(Clone, Copy)]
enum GroupKind {
    All,
    AllSettled,
    Any,
}

struct Group {
    capability: Capability,
    kind: GroupKind,
    values: usize,
    remaining: usize,
    rejection_source: ClassicErrorVisibility,
}
struct Element {
    group: usize,
    index: usize,
    called: bool,
}

#[derive(Clone)]
pub(super) enum Closure {
    Resolve {
        pair: usize,
        reject: bool,
    },
    Capture {
        slot: usize,
    },
    Finally {
        handler: usize,
        constructor: usize,
        reject: bool,
    },
    FinallyValue {
        value: Value,
        rejection: Option<ClassicErrorVisibility>,
    },
    Element {
        element: usize,
        reject: bool,
    },
}

impl Closure {
    // The closure record itself resides in the charged function arena.
    pub(super) fn retained_bytes(&self) -> usize {
        match self {
            Self::FinallyValue { value, .. } => value.bytes(),
            _ => 0,
        }
    }
    fn arity(&self) -> usize {
        match self {
            Self::Capture { .. } => 2,
            Self::FinallyValue { .. } => 0,
            _ => 1,
        }
    }
}

enum Job {
    Thenable {
        promise: usize,
        receiver: Value,
        then: Value,
        source_floor: Option<ClassicErrorVisibility>,
    },
    Reaction {
        capability: Capability,
        handler: Option<usize>,
        value: Value,
        rejection: Option<ClassicErrorVisibility>,
    },
    StreamIteration {
        output: usize,
        action: StreamIterationReaction,
        value: Value,
        rejection: Option<ClassicErrorVisibility>,
    },
    StreamController {
        stream: usize,
        action: ControllerStep,
        value: Value,
        rejection: Option<ClassicErrorVisibility>,
    },
    Callback(usize),
    Await { frame: Box<Activation>, value: Value, rejection: Option<ClassicErrorVisibility> },
    /// A native stable-state procedure owns no ECMAScript references. It runs
    /// in the host document, sharing FIFO order and all normal job allowances.
    Host(u64),
    // Host-free cancellation retains only the ticket until a host boundary can
    // retire it. The existing deque owns this storage; no cleanup allocation.
    CancelledHost(u64),
    MutationObservers,
    /// Options have left lists that show a copy of the chosen one.
    Choices,
}

#[derive(Clone, Copy)]
enum JobRealm {
    // A reaction without a handler has no host-designated reporting realm.
    NoRealm,
    // None inside this variant is the genuine main realm.
    Designated(Option<usize>),
}

type QueuedJob = (JobRealm, Job);

impl Job {
    fn allocation_kind(&self) -> usize {
        match self { Self::Callback(_) | Self::Host(_) | Self::CancelledHost(_) | Self::MutationObservers | Self::Choices => 0, Self::Reaction { .. } | Self::Await { .. } | Self::StreamIteration { .. } | Self::StreamController { .. } => 1, Self::Thenable { .. } => 2 }
    }

    fn payload_bytes(&self) -> usize {
        match self {
                Self::Thenable { receiver, then, .. } => receiver.bytes() + then.bytes(),
                Self::Await { frame, value, .. } => frame.retained_bytes() + value.bytes(),
                Self::StreamIteration { action, value, .. } => action.retained_bytes() + value.bytes(),
                Self::StreamController { value, .. } => value.bytes(),
                Self::Reaction {
                    capability, value, ..
                } => {
                    capability.promise.bytes()
                        + capability.resolve.bytes()
                        + capability.reject.bytes()
                        + value.bytes()
                }
                Self::Callback(_) | Self::Host(_) | Self::CancelledHost(_) | Self::MutationObservers | Self::Choices => 0,
            }
    }
}

#[derive(Default)]
struct AllocationTrace {
    active: Option<(usize, usize)>,
    started: [usize; 3],
    succeeded: [usize; 3],
    scripts: [usize; 3],
}

#[derive(Default)]
pub(super) struct Arena {
    pub(super) prototype: Option<usize>,
    pub(super) constructor: Option<usize>,
    // Intrinsic realm switches replace only the roots above, preserving this
    // owner for the whole Runtime and every native capability it has issued.
    native_owner: Arc<()>,
    count: usize,
    reactions: usize,
    pairs: Vec<ResolvingPair>,
    capabilities: Vec<CapabilitySlot>,
    groups: Vec<Group>,
    elements: Vec<Element>,
    pub(super) pipes: Vec<super::fetch_body_stream::Pipe>,
    pub(super) tees: Vec<usize>,
    pub(super) child_transforms: Vec<usize>,
    transform_observer_cleanup: Option<usize>,
    transform_then: Option<TransformThen>,
    jobs: VecDeque<QueuedJob>,
    pending_rejections: Vec<usize>,
    first_diagnostic_rejection: Option<usize>,
    rejection_notifications: VecDeque<RejectionNotification>,
    saw_outstanding_rejection: bool,
    rejection_notifications_retired: bool,
    cancelled_host_jobs: usize,
    /// An interruption has left jobs for the next turn.
    interrupted: Option<Instant>,
    draining: bool,
    allocation_trace: AllocationTrace,
    jobs_started: [usize; 3],
    jobs_succeeded: [usize; 3],
}

impl Capability {
    fn reachability_edges(&self, add: &mut impl FnMut(super::function_reachability::Edge)) {
        for value in [&self.promise, &self.resolve, &self.reject] { super::function_reachability::Edge::value(value, add); }
    }
}

impl Data {
    fn reaction_storage_bytes(&self) -> usize {
        self.reactions.iter().fold(self.reactions.capacity() * std::mem::size_of::<Reaction>(),
            |bytes, reaction| bytes + reaction.payload_bytes())
    }

    pub(super) fn reachability_cost(&self) -> usize {
        1 + self.stream_transform.map_or(0, |owner| 1 + usize::from(owner.next.is_some())
            + usize::from(owner.producer.is_some()))
            + self.reactions.iter().map(Reaction::reachability_cost).sum::<usize>()
    }

    pub(super) fn await_environment_roots(&self, roots: &mut Vec<usize>) {
        for reaction in &self.reactions {
            if let Reaction::Await(frame) = reaction { frame.environment_roots(roots); }
        }
    }

    pub(super) fn reachability_edges(&self, add: &mut impl FnMut(super::function_reachability::Edge)) {
        use super::function_reachability::Edge;
        match &self.state { State::Fulfilled(value) | State::Rejected(value) => Edge::value(value, add), State::Pending => {} }
        if let Some(owner) = self.stream_transform {
            add(Edge::Object(owner.transform));
            if let Some(next) = owner.next { add(Edge::Object(next)); }
            if let Some(producer) = owner.producer { add(Edge::Object(producer)); }
        }
        for reaction in &self.reactions {
            reaction.reachability_edges(add);
        }
    }
}

impl Closure {
    pub(super) fn reachability_edges(&self, add: &mut impl FnMut(super::function_reachability::Edge)) {
        use super::function_reachability::Edge;
        match self {
            Self::Finally { handler, constructor, .. } => { add(Edge::Function(*handler)); add(Edge::Function(*constructor)); }
            Self::FinallyValue { value, .. } => Edge::value(value, add),
            // Pair/slot/group metadata are conservatively rooted by Arena.
            _ => {}
        }
    }
}

impl Arena {
    pub(super) fn await_environment_roots(&self, roots: &mut Vec<usize>) {
        for (_, job) in &self.jobs {
            if let Job::Await { frame, .. } = job { frame.environment_roots(roots); }
        }
    }

    pub(super) fn reachability_cost(&self) -> usize {
        let jobs: usize = self.jobs.iter().map(|(_, job)| match job {
            Job::Await { frame, .. } => 1 + frame.reachability_cost(),
            _ => 5,
        }).sum();
        2 + self.pairs.len() + self.capabilities.len() * 2 + self.groups.len() * 4 + jobs
            + 4 * usize::from(self.transform_then.is_some())
            + self.pending_rejections.len() + self.rejection_notifications.len()
            + self.pipes.iter().map(|pipe| pipe.reachability_cost()).sum::<usize>()
    }

    pub(super) fn reachability_is_inactive(&self) -> bool {
        !self.draining && self.allocation_trace.active.is_none()
    }

    pub(super) fn reachability_job_is_registered(&self, registrations: usize) -> bool {
        if self.draining { registrations == 1 && self.allocation_trace.active.is_some() }
        else { registrations == 0 && self.allocation_trace.active.is_none() }
    }

    pub(super) fn reachability_edges(&self, add: &mut impl FnMut(super::function_reachability::Edge)) {
        use super::function_reachability::Edge;
        if let Some(id) = self.prototype { add(Edge::Object(id)); }
        if let Some(id) = self.constructor { add(Edge::Function(id)); }
        if let Some(observation) = self.transform_then {
            add(Edge::Object(observation.producer));
            add(Edge::Object(observation.owner));
            add(Edge::Function(observation.fulfill));
            add(Edge::Function(observation.reject));
        }
        for pair in &self.pairs { add(Edge::Object(pair.promise)); }
        for slot in &self.capabilities {
            for value in [&slot.resolve, &slot.reject].into_iter().flatten() { Edge::value(value, add); }
        }
        for group in &self.groups { group.capability.reachability_edges(add); add(Edge::Object(group.values)); }
        for &promise in &self.pending_rejections { add(Edge::Object(promise)); }
        for task in &self.rejection_notifications { add(Edge::Object(task.promise)); }
        for pipe in &self.pipes { pipe.reachability_edges(add); }
        for (_, job) in &self.jobs {
            match job {
                Job::Host(_) | Job::CancelledHost(_) | Job::MutationObservers | Job::Choices => {},
                Job::Callback(id) => add(Edge::Function(*id)),
                Job::Await { frame, value, .. } => {
                    frame.reachability_edges(add);
                    Edge::value(value, add);
                }
                Job::Thenable { promise, receiver, then, .. } => {
                    add(Edge::Object(*promise)); Edge::value(receiver, add); Edge::value(then, add);
                }
                Job::StreamController { stream, value, .. } => {
                    add(Edge::Object(*stream));
                    Edge::value(value, add);
                }
                Job::StreamIteration { output, action, value, .. } => {
                    add(Edge::Object(*output));
                    action.reachability_edges(add);
                    Edge::value(value, add);
                }
                Job::Reaction { capability, handler, value, .. } => {
                    capability.reachability_edges(add);
                    if let Some(id) = handler { add(Edge::Function(*id)); }
                    Edge::value(value, add);
                }
            }
        }
    }
}

impl Runtime {
    pub(super) fn microtask_allocation_diagnostic(&self) -> String {
        let trace = &self.promises.allocation_trace;
        let mut scripts = trace.scripts;
        if let Some((kind, first)) = trace.active {
            scripts[kind] = scripts[kind].saturating_add(self.function_arena.script_created.saturating_sub(first));
        }
        let active = trace.active.map(|(kind, _)| ["callback", "reaction", "thenable"][kind]);
        format!("microtasks-active={active:?}; callback/reaction/thenable-started={:?}; succeeded={:?}; script-created={scripts:?}; queued={}; resolving-pairs={}; promises={}",
            trace.started, trace.succeeded, self.promises.jobs.len(), self.promises.pairs.len(), self.promises.count)
    }

    fn promise_retain(&mut self, bytes: usize) -> Result<(), Fault> {
        if self.value_bytes.saturating_add(bytes) > self.limits.heap.retained_values {
            return Err(Fault::new(format!("Retained value limit reached ({} bytes).", self.limits.heap.retained_values)));
        }
        self.work(bytes)?;
        self.value_bytes += bytes;
        Ok(())
    }

    pub(super) fn initialize_promises(&mut self) -> Result<(), Fault> {
        let constructor = self.native_function(Builtin::Promise(Op::Constructor), "Promise")?;
        let Value::Function(index) = constructor else {
            unreachable!()
        };
        self.promises.constructor = Some(index);
        self.put_binding(
            self.global_environment,
            "Promise".into(),
            Some(constructor),
            Declaration::Var,
            false,
        )?;
        let prototype = self.new_object(None)?;
        self.promises.prototype = Some(prototype);
        self.store_symbol_property(prototype, self.symbol_to_string_tag.unwrap(), Value::String("Promise".into()), Some((false, false, true)))?;
        self.constructor_prototype("Promise", Value::Object(prototype))?;
        for (name, op) in [
            ("then", Op::Then),
            ("catch", Op::Catch),
            ("finally", Op::Finally),
        ] {
            self.prototype_method(prototype, name, Builtin::Promise(op))?;
        }
        let properties = self.ordinary_id(Ordinary::Function(index))?;
        for (name, op) in [
            ("resolve", Op::Resolve),
            ("reject", Op::Reject),
            ("all", Op::All),
            ("race", Op::Race),
            ("allSettled", Op::AllSettled),
            ("any", Op::Any),
            ("withResolvers", Op::WithResolvers),
            ("try", Op::Try),
        ] {
            self.prototype_method(properties, name, Builtin::Promise(op))?;
        }
        let getter = self.native_function(Builtin::Promise(Op::Species), "get [Symbol.species]")?;
        let Value::Function(getter) = getter else {
            unreachable!()
        };
        let key = self.symbol_species.unwrap();
        self.store_symbol_property(
            properties,
            key,
            Value::Undefined,
            Some((false, false, true)),
        )?;
        self.objects[properties]
            .symbol_properties
            .get_mut(&key)
            .unwrap()
            .accessor = Some(Accessors {
            get: Some(getter),
            set: None,
        });
        let array = self.binding_value(self.global_environment, "Array")?;
        let array = self.ordinary_id(self.ordinary_required(&array)?)?;
        let array_getter =
            self.native_function(Builtin::Promise(Op::Species), "get [Symbol.species]")?;
        let Value::Function(array_getter) = array_getter else {
            unreachable!()
        };
        self.store_symbol_property(array, key, Value::Undefined, Some((false, false, true)))?;
        self.objects[array]
            .symbol_properties
            .get_mut(&key)
            .unwrap()
            .accessor = Some(Accessors {
            get: Some(array_getter),
            set: None,
        });
        self.initialize_aggregate_error()?;
        let callback =
            self.native_function(Builtin::Promise(Op::QueueMicrotask), "queueMicrotask")?;
        self.put_binding(
            self.global_environment,
            "queueMicrotask".into(),
            Some(callback),
            Declaration::Var,
            false,
        )
    }

    fn promise_function(&mut self, closure: Closure) -> Result<Value, Fault> {
        self.step()?;
        if self.function_count_refused(1) {
            return Err(self.function_limit_fault("promise-closure"));
        }
        let length = closure.arity();
        self.prepare_function_slot_storage()?;
        self.promise_retain(closure.retained_bytes())?;
        let allocation = self.insert_function_slot(Function::Promise(closure))?;
        self.initialize_function_properties(allocation, "", length, false)?;
        Ok(Value::Function(allocation.id))
    }

    fn new_promise(&mut self) -> Result<usize, Fault> {
        #[cfg(test)]
        if self.limits.test_entry_arenas && self.promises.count >= self.limits.capacity.promises {
            return Err(Fault::new(format!("Promise identity limit reached ({}).", self.limits.capacity.promises)));
        }
        let count = self.promises.count.checked_add(1).ok_or_else(|| Fault::new("Promise identity counter overflow."))?;
        self.promise_retain(std::mem::size_of::<Data>())?;
        let object = match self.new_object(None) {
            Ok(object) => object,
            Err(error) => { self.value_bytes -= std::mem::size_of::<Data>(); return Err(error); }
        };
        self.mark_environment_root_object(object);
        self.objects[object].prototype = self.promises.prototype.map(Ordinary::Object);
        self.objects[object].promise = Some(Data {
            state: State::Pending,
            reactions: Vec::new(),
            handled: false,
            defers_unpublished_rejection: false,
            internal_stream_result: false,
            stream_transform: None,
            transform_observer_cleanup: TransformObserverCleanup::Unqueued,
            reported: false,
            rejection_source: ClassicErrorVisibility::DiagnosticOnly,
            outstanding_rejection: false,
        });
        self.promises.count = count;
        Ok(object)
    }

    pub(super) fn new_stream_reader_promise(&mut self, closed: bool) -> Result<usize, Fault> {
        let promise = self.new_promise()?;
        if closed {
            // This Promise has neither been exposed nor acquired reactions.
            self.objects[promise].promise.as_mut().unwrap().state = State::Fulfilled(Value::Undefined);
        }
        Ok(promise)
    }

    pub(super) fn mark_internal_stream_result(&mut self, promise: usize) {
        let data = self.objects[promise].promise.as_mut().unwrap();
        data.internal_stream_result = true;
        data.handled = true;
    }

    pub(super) fn retire_abandoned_stream_promise(&mut self, promise: usize) {
        self.unlink_transform_promise(promise);
        let data = self.objects[promise].promise.as_mut().unwrap();
        if matches!(data.state, State::Pending) {
            self.value_bytes -= data.reaction_storage_bytes();
            self.promises.reactions -= data.reactions.len();
            data.reactions = Vec::new();
            data.handled = true;
            data.reported = true;
            data.state = State::Rejected(Value::Undefined);
        }
    }

    pub(super) fn discard_internal_stream_result(&mut self, promise: usize) {
        let Some(data) = self.objects.get_mut(promise).and_then(|object| object.promise.as_mut())
        else { return };
        if data.internal_stream_result && matches!(data.state, State::Pending) {
            self.value_bytes -= data.reaction_storage_bytes();
            self.promises.reactions -= data.reactions.len();
            data.reactions = Vec::new();
        }
    }

    pub(super) fn retire_tee_iterator_chain(&mut self, iterator: usize, mut promise: usize) {
        while self.stream_promise_pending(promise) {
            let data = self.objects[promise].promise.as_ref().unwrap();
            let mut next = None;
            let mut outward = None;
            for reaction in &data.reactions {
                match reaction {
                    Reaction::StreamIteration {
                        output, action: StreamIterationReaction::Start { iterator: owner, .. },
                    } if *owner == iterator => next = Some(*output),
                    Reaction::StreamIteration {
                        output, action: StreamIterationReaction::Return(_),
                    } => outward = Some(*output),
                    _ => {}
                }
            }
            self.retire_abandoned_stream_promise(promise);
            if let Some(outward) = outward {
                self.retire_abandoned_stream_promise(outward);
            }
            let Some(next) = next else { break };
            promise = next;
        }
    }

    // The private bridge carries native records. Only the iterator's exposed
    // result Promise observes thenable resolution on its JavaScript record.
    pub(super) fn resolve_stream_result(
        &mut self, promise: usize, result: Value, host: &mut dyn Host,
    ) -> Result<(), Fault> {
        self.resolve_stream_result_observing(promise, result, host, &mut false)
    }

    pub(super) fn resolve_stream_result_observing(
        &mut self, promise: usize, result: Value, host: &mut dyn Host, observed: &mut bool,
    ) -> Result<(), Fault> {
        self.resolve_stream_result_for_transform(promise, result, None, host, observed)
    }

    pub(super) fn resolve_stream_result_for_transform(
        &mut self, promise: usize, result: Value, transform: Option<usize>, host: &mut dyn Host,
        observed: &mut bool,
    ) -> Result<(), Fault> {
        if self.objects[promise].promise.as_ref().unwrap().internal_stream_result {
            let outcome = self.promise_settle(promise, result, false);
            *observed |= !self.stream_promise_pending(promise);
            outcome
        } else {
            if let Some(transform) = transform {
                self.link_transform_promise(promise, transform);
            }
            let outcome = self.resolve_promise_observing_value(promise, result, host, observed);
            if outcome.is_err() {
                self.unlink_transform_promise(promise);
            }
            outcome
        }
    }

    // Only engine-owned assimilation Promises and discarded intrinsic-then
    // results are linked. Shared author producers remain independent.
    fn link_transform_promise(&mut self, promise: usize, transform: usize) {
        let head = self.pending_transform_assimilations(transform).replace(promise);
        if let Some(head) = head {
            self.objects[head].promise.as_mut().unwrap().stream_transform.as_mut().unwrap().previous = Some(promise);
        }
        self.objects[promise].promise.as_mut().unwrap().stream_transform = Some(TransformPromiseOwner {
            transform, previous: None, next: head, producer: None,
        });
    }

    fn unlink_transform_promise(&mut self, promise: usize) {
        let Some(owner) = self.objects[promise].promise.as_mut().unwrap().stream_transform.take() else { return };
        if let Some(previous) = owner.previous {
            self.objects[previous].promise.as_mut().unwrap().stream_transform.as_mut().unwrap().next = owner.next;
        } else {
            *self.pending_transform_assimilations(owner.transform) = owner.next;
        }
        if let Some(next) = owner.next {
            self.objects[next].promise.as_mut().unwrap().stream_transform.as_mut().unwrap().previous = owner.previous;
        }
        if let Some(producer) = owner.producer {
            self.schedule_transform_observer_cleanup(Some(producer), [None, None]);
        }
    }

    fn can_resolve_stream_promise(&mut self, promise: usize, host: &dyn Host) -> bool {
        let owner = self.objects[promise].promise.as_ref().unwrap().stream_transform;
        if owner.is_some_and(|owner| !self.active_transform(owner.transform, host)) {
            self.retire_abandoned_stream_promise(promise);
        }
        self.stream_promise_pending(promise)
    }

    pub(super) fn stream_promise_rejected(&self, promise: usize) -> bool {
        matches!(self.objects[promise].promise.as_ref().unwrap().state, State::Rejected(_))
    }

    pub(super) fn stream_promise_fulfilled(&self, promise: usize) -> bool {
        matches!(self.objects[promise].promise.as_ref().unwrap().state, State::Fulfilled(_))
    }

    pub(super) fn stream_promise_pending(&self, promise: usize) -> bool {
        matches!(self.objects[promise].promise.as_ref().unwrap().state, State::Pending)
    }

    pub(super) fn discard_unexposed_stream_promise(&mut self, promise: usize) {
        debug_assert!(self.stream_promise_pending(promise));
        debug_assert!(self.objects[promise].promise.as_ref().unwrap().reactions.is_empty());
        self.promises.count -= 1;
    }

    pub(super) fn reclaim_unexposed_stream_promise(&mut self, promise: usize) {
        self.discard_unexposed_stream_promise(promise);
        self.objects.discard(promise, &mut self.free_objects);
        self.value_bytes -= std::mem::size_of::<Data>();
    }

    pub(super) fn mark_stream_closed_handled(&mut self, promise: usize) {
        self.objects[promise].promise.as_mut().unwrap().handled = true;
    }

    pub(super) fn reject_handled_stream_promise(&mut self, promise: usize) -> Result<(), Fault> {
        let fault = Fault::exception("TypeError", "ReadableStream reader lock was released.");
        self.with_promise_exception(fault, |runtime, reason| {
            runtime.mark_stream_closed_handled(promise);
            runtime.promise_settle(promise, reason, true)
        })
    }

    pub(super) fn new_released_stream_promise(&mut self) -> Result<usize, Fault> {
        let fault = Fault::exception("TypeError", "ReadableStream reader lock was released.");
        self.with_promise_exception(fault, |runtime, reason| {
            let promise = runtime.new_promise()?;
            let data = runtime.objects[promise].promise.as_mut().unwrap();
            // The TypeError is an object and adds no inline retained bytes.
            data.state = State::Rejected(reason);
            data.handled = true;
            Ok(promise)
        })
    }

    /// EvaluateAsyncFunctionBody creates its result in the callee's realm
    /// before parameter initialization. Both parameter and body exceptions
    /// reject this Promise, and host or resource failures still escape.
    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    pub(super) fn async_function_body(
        &mut self, program: &std::rc::Rc<super::Program>, template: usize,
        callee: usize, parent: usize, args: &[Value], this: &Value, host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let promise = self.new_promise()?;
        let marker = self.transient_marker();
        let result = (|| {
            self.push_transient_root(super::function_reachability::Edge::Object(promise))?;
            if program.templates[template].resumption_plan.is_empty() {
                let completion = self.script_parameters_and_body(program, template, callee, parent, args, this, host);
                // The body has ended and its scope may be gone. What settles
                // the promise can start a collection, which must not find it.
                if !program.templates[template].arrow {
                    if let Some(ended) = self.invocation.take() { self.forget_environment_root(ended.environment); }
                }
                self.finish_async_result(promise, completion, host)?;
            } else {
                self.prepare_await_body(program, template, callee, parent, args, this, promise, host)?;
            }
            Ok(Value::Object(promise))
        })();
        self.restore_transient_marker(marker);
        result
    }

    pub(super) fn finish_async_result(&mut self, promise: usize, completion: Result<Value, Fault>, host: &mut dyn Host) -> Result<(), Fault> {
        match completion {
            Ok(value) => {
                let marker = self.root_marker();
                let resolved = self.push_transient_value(&value).and_then(|()| self.resolve_promise(promise, value, host));
                self.restore_root_marker(marker);
                resolved
            }
            Err(error) => self.with_promise_exception(error, |runtime, reason| {
                runtime.promise_settle(promise, reason, true)
            }),
        }
    }

    /// Return a genuine intrinsic Promise for a native result. JavaScript
    /// exceptions reject it; resource and host failures remain fatal.
    pub(super) fn promise_from_native_result(
        &mut self, result: Result<Value, Fault>,
    ) -> Result<Value, Fault> {
        if result.as_ref().is_err_and(|error| error.exception.is_none()) {
            return result;
        }
        let promise = self.new_promise()?;
        match result {
            Ok(value) => self.promise_settle(promise, value, false)?,
            Err(error) => self.with_promise_exception(error, |runtime, reason| {
                runtime.promise_settle(promise, reason, true)
            })?,
        }
        Ok(Value::Object(promise))
    }

    /// Export a genuine pending Promise with the active realm's intrinsic
    /// prototype, independently of the replaceable global Promise binding.
    pub(super) fn new_native_promise(&mut self) -> Result<(NativePromise, Value), Fault> {
        let result = self.new_unpublished_native_promise()?;
        self.pin_exported_value(&result.1);
        Ok(result)
    }

    pub(super) fn new_unpublished_native_promise(&mut self) -> Result<(NativePromise, Value), Fault> {
        let object = self.new_promise()?;
        let value = Value::Object(object);
        Ok((NativePromise {
            object,
            realm: self.active_realm,
            owner: self.promises.native_owner.clone(),
        }, value))
    }

    pub(super) fn discard_unpublished_native_promise(&mut self, token: &NativePromise) {
        if self.native_promise_pending(token) == Ok(true) {
            self.discard_unexposed_stream_promise(token.object);
            self.objects.discard(token.object, &mut self.free_objects);
            self.value_bytes -= std::mem::size_of::<Data>();
        }
    }

    pub(super) fn retire_unpublished_native_promise(&mut self, token: &NativePromise) {
        if self.native_promise_pending(token) != Ok(true) {
            return;
        }
        if self.objects.is_newest(token.object) {
            self.discard_unpublished_native_promise(token);
        } else {
            // A partly prepared result may have left objects after the
            // promise. Retire it in place without reporting a script rejection.
            self.objects[token.object].promise.as_mut().unwrap().handled = true;
            self.retire_failed_fetch_promise(token);
        }
    }

    pub(super) fn defer_unpublished_native_rejection(&mut self, token: &NativePromise) {
        debug_assert_eq!(self.native_promise_pending(token), Ok(true));
        self.objects[token.object].promise.as_mut().unwrap().defers_unpublished_rejection = true;
    }

    pub(super) fn defers_unpublished_native_rejection(&self, object: usize) -> bool {
        self.objects[object].promise.as_ref().unwrap().defers_unpublished_rejection
    }

    pub(super) fn publish_deferred_native_rejection(&mut self, token: &NativePromise) -> Result<(), Fault> {
        let data = self.objects[token.object].promise.as_mut().unwrap();
        data.defers_unpublished_rejection = false;
        if matches!(data.state, State::Rejected(_)) {
            self.track_promise_rejection(token.object)?;
        }
        Ok(())
    }

    pub(crate) fn native_promise_pending(&self, token: &NativePromise) -> Result<bool, String> {
        if !Arc::ptr_eq(&token.owner, &self.promises.native_owner) {
            return Err("Native Promise belongs to another Runtime.".into());
        }
        let data = self.objects.get(token.object).and_then(|object| object.promise.as_ref())
            .ok_or_else(|| "Invalid native Promise identity.".to_string())?;
        Ok(matches!(data.state, State::Pending))
    }

    /// Settle once in the Promise's creation realm. Reactions remain ordinary
    /// queued microtasks; this entry never invokes JavaScript or checkpoints.
    pub(crate) fn settle_native_promise(
        &mut self, token: &NativePromise, outcome: NativePromiseOutcome,
    ) -> Result<bool, String> {
        if !self.native_promise_pending(token)? { return Ok(false); }
        if self.job_failed_fatally {
            return Err("Native Promise settlement requires a new job after a fatal failure.".into());
        }
        let result = self.with_intrinsic_realm(token.realm, |runtime| {
            let (value, reject) = match outcome {
                NativePromiseOutcome::Fulfill => (Value::Undefined, false),
                NativePromiseOutcome::RejectDom { name, message } =>
                    (runtime.native_dom_exception(name, &message)?, true),
            };
            runtime.promise_settle(token.object, value, reject)?;
            Ok(true)
        });
        if result.as_ref().is_err_and(|error| error.exception.is_none()) {
            self.job_failed_fatally = true;
            self.cancel_microtasks();
        }
        result.map_err(|error| self.display_fault(error))
    }

    pub(crate) fn settle_fetch_response_head(
        &mut self,
        token: &NativePromise,
        head: &crate::script_request_core::ResponseHead,
        download: Option<super::fetch_network::Download>,
        host: &mut dyn Host,
    ) -> Result<bool, String> {
        if !self.native_promise_pending(token)? {
            return Ok(false);
        }
        if self.job_failed_fatally {
            return Err("Fetch response requires a new job after a fatal failure.".into());
        }
        let marker = self.root_marker();
        let result = self.with_intrinsic_realm(token.realm, |runtime| {
            let body = download.map_or_else(|| super::fetch_body::BufferedBody::from_backing(None),
                super::fetch_body::BufferedBody::from_download);
            let response = runtime.prepare_rooted_network_response(head, body)?;
            if let Err(error) = runtime.resolve_promise(token.object, response, host) {
                runtime.with_promise_exception(error, |runtime, reason| {
                    runtime.promise_settle(token.object, reason, true)
                })?;
            }
            Ok(true)
        });
        self.restore_root_marker(marker);
        self.finish_fetch_terminal_settlement(token, result)
    }

    pub(super) fn reject_fetch_with_reason(
        &mut self,
        token: &NativePromise,
        reason: Value,
    ) -> Result<(), Fault> {
        if !self.native_promise_pending(token).map_err(Fault::new)? {
            return Ok(());
        }
        self.with_intrinsic_realm(token.realm, |runtime| {
            runtime.promise_settle(token.object, reason, true)
        })
    }

    pub(crate) fn settle_fetch_network_error(
        &mut self,
        token: &NativePromise,
    ) -> Result<(), String> {
        if !self.native_promise_pending(token)? {
            return Ok(());
        }
        let result = self.with_intrinsic_realm(token.realm, |runtime| {
            let error = runtime.error_object("TypeError", Some("Fetch network request failed.".into()))?;
            runtime.promise_settle(token.object, error, true)
        });
        self.finish_fetch_terminal_settlement(token, result)
    }

    pub(super) fn finish_fetch_terminal_settlement<T>(
        &mut self,
        token: &NativePromise,
        result: Result<T, Fault>,
    ) -> Result<T, String> {
        result.map_err(|fault| {
            self.retire_failed_fetch_promise(token);
            self.job_failed_fatally = true;
            self.cancel_microtasks();
            self.display_fault(fault)
        })
    }

    pub(super) fn retire_failed_fetch_promise(&mut self, token: &NativePromise) {
        // Terminal refusal cannot retry after releasing the request. Use a
        // zero-storage value and retain the original fatal job diagnostic.
        if self.native_promise_pending(token) == Ok(true) {
            let _ = self.with_intrinsic_realm(token.realm, |runtime| {
                runtime.promise_settle_admitted(token.object, Value::Undefined, true)
            });
        }
    }

    /// Native value results use ordinary Promise resolution, including an
    /// observable then getter and queued thenable assimilation. Fatal resource
    /// faults retain their original channel.
    pub(super) fn resolved_native_operation(&mut self, result:Result<Value,Fault>, host:&mut dyn Host)->Result<Value,Fault> {
        let value=match result {Ok(value)=>value,Err(fault)=>return self.rejected_native_operation(fault)};
        let marker=self.root_marker();
        let result=self.push_transient_value(&value).and_then(|()| {
            let (token,promise)=self.new_native_promise()?;
            self.finish_async_result(token.object,Ok(value),host)?;
            Ok(promise)
        });
        self.restore_root_marker(marker);
        result
    }

    /// Promise-returning native operations reject ordinary exceptions. A typed
    /// resource or capability failure must continue through the fatal path.
    pub(super) fn rejected_native_operation(&mut self, fault: Fault) -> Result<Value, Fault> {
        self.with_promise_exception(fault, |runtime, reason| {
            let (token, value) = runtime.new_native_promise()?;
            runtime.promise_settle(token.object, reason, true)?;
            Ok(value)
        })
    }

    fn resolving_pair(
        &mut self,
        promise: usize,
        source_floor: Option<ClassicErrorVisibility>,
    ) -> Result<(Value, Value), Fault> {
        #[cfg(test)]
        if self.limits.test_entry_arenas && self.promises.pairs.len() >= self.limits.capacity.functions {
            return Err(Fault::new(format!("Promise resolving-pair limit reached ({}).", self.limits.capacity.promises)));
        }
        let growth = super::limits::prepare_retained_growth(&self.promises.pairs, 1,
            self.limits.heap.retained_values.saturating_sub(self.value_bytes))?;
        self.work(std::mem::size_of::<ResolvingPair>().saturating_mul(if growth.added == 0 { 1 } else { self.promises.pairs.len().saturating_add(1) }))?;
        self.value_bytes += growth.added;
        growth.commit(&mut self.promises.pairs);
        let pair = self.promises.pairs.len();
        self.promises.pairs.push(ResolvingPair {
            promise,
            used: false,
            source_floor,
        });
        let resolve = self.promise_function(Closure::Resolve {
            pair,
            reject: false,
        })?;
        let reject = self.promise_function(Closure::Resolve { pair, reject: true })?;
        Ok((resolve, reject))
    }

    pub(super) fn with_promise_exception<T>(
        &mut self, fault: Fault, settle: impl FnOnce(&mut Self, Value) -> Result<T, Fault>,
    ) -> Result<T, Fault> {
        if fault.exception.is_none() {
            return Err(fault);
        }
        // The producing script may already have unwound before a constructor,
        // reaction, or async function converts its exception into a rejection.
        // A tagged exception carries the actual source of its producing script.
        // An absent tag leaves the current classification in force.
        let previous = match fault.classic_visibility {
            Some(source) if self.active_realm.is_some() =>
                self.enter_classic_source(source.restrict(ClassicErrorVisibility::DiagnosticOnly)),
            Some(source) => self.enter_classic_source(source),
            None => self.active_classic_source,
        };
        self.record_caught_error(&fault, "Promise");
        let reason = match *fault.exception.unwrap() {
            Exception::Value(value) => Ok(value),
            Exception::Error(name) => self.materialize_native_error(name, fault.message, fault.location),
        };
        let result = reason.and_then(|reason| settle(self, reason));
        self.active_classic_source = previous;
        result
    }

    fn reject_promise_exception(&mut self, reject: Value, fault: Fault, host: &mut dyn Host) -> Result<(), Fault> {
        self.with_promise_exception(fault, |runtime, reason| {
            runtime.call_value(reject, &[reason], Value::Undefined, host).map(|_| ())
        })
    }

    pub(super) fn construct_promise(
        &mut self,
        args: &[Value],
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        self.check_native_call_stack("Function call")?;
        self.call_depth += 1;
        let result = (|| {
            let executor = args.first().unwrap_or(&Value::Undefined);
            if !matches!(executor, Value::Function(_)) {
                return Err(Fault::exception(
                    "TypeError",
                    "Promise executor must be callable.",
                ));
            }
            let promise = self.new_promise()?;
            let (resolve, reject) = self.resolving_pair(promise, None)?;
            if let Err(error) = self.call_value(
                executor.clone(),
                &[resolve, reject.clone()],
                Value::Undefined,
                host,
            ) {
                self.reject_promise_exception(reject, error, host)?;
            }
            Ok(Value::Object(promise))
        })();
        self.call_depth -= 1;
        result
    }

    fn new_promise_capability(
        &mut self,
        constructor: Value,
        host: &mut dyn Host,
    ) -> Result<Capability, Fault> {
        if !self.from_constructor(&constructor)? {
            return Err(Fault::exception(
                "TypeError",
                "Promise capability requires a constructor.",
            ));
        }
        if matches!(constructor, Value::Function(index) if Some(index) == self.promises.constructor)
        {
            let promise = self.new_promise()?;
            let (resolve, reject) = self.resolving_pair(promise, None)?;
            return Ok(Capability {
                promise: Value::Object(promise),
                resolve,
                reject,
            });
        }
        #[cfg(test)]
        if self.limits.test_entry_arenas && self.promises.capabilities.len() >= self.limits.capacity.functions {
            return Err(Fault::new(format!("Promise capability limit reached ({}).", self.limits.capacity.promises)));
        }
        let growth = super::limits::prepare_retained_growth(&self.promises.capabilities, 1,
            self.limits.heap.retained_values.saturating_sub(self.value_bytes))?;
        self.work(std::mem::size_of::<CapabilitySlot>().saturating_mul(if growth.added == 0 { 1 } else { self.promises.capabilities.len().saturating_add(1) }))?;
        self.value_bytes += growth.added;
        growth.commit(&mut self.promises.capabilities);
        let slot = self.promises.capabilities.len();
        self.promises.capabilities.push(CapabilitySlot {
            resolve: None,
            reject: None,
        });
        let executor = self.promise_function(Closure::Capture { slot })?;
        let promise = self.construct_value(constructor, &[executor], host)?;
        let data = &self.promises.capabilities[slot];
        let (Some(Value::Function(resolve)), Some(Value::Function(reject))) =
            (&data.resolve, &data.reject)
        else {
            return Err(Fault::exception(
                "TypeError",
                "Promise capability resolve and reject must be callable.",
            ));
        };
        Ok(Capability {
            promise,
            resolve: Value::Function(*resolve),
            reject: Value::Function(*reject),
        })
    }

    fn promise_enqueue(&mut self, job: Job) -> Result<(), Fault> {
        self.step()?;
        #[cfg(test)]
        if self.limits.test_entry_arenas && self.promises.jobs.len() >= self.limits.capacity.promises {
            return Err(Fault::new(format!("Microtask queue limit reached ({}).", self.limits.capacity.promises)));
        }
        let payload = job.payload_bytes();
        let available = self.limits.heap.retained_values.saturating_sub(self.value_bytes);
        let available = available.checked_sub(payload)
            .ok_or_else(|| Fault::new("Retained value microtask payload exceeds storage allowance."))?;
        let before = self.promises.jobs.capacity();
        let mut replacement = None;
        let mut added = 0;
        if self.promises.jobs.len() == before {
            let slot = std::mem::size_of::<QueuedJob>();
            let growth = before.max(4).min(available / slot);
            if growth == 0 { return Err(Fault::new("Retained value microtask queue exceeds storage allowance.")); }
            let capacity = before.checked_add(growth).ok_or_else(|| Fault::new("Microtask queue capacity overflow."))?;
            let mut next = VecDeque::new();
            next.try_reserve_exact(capacity).map_err(|_| Fault::new("Cannot allocate microtask queue storage."))?;
            added = next.capacity().checked_sub(before).and_then(|slots| slots.checked_mul(slot))
                .filter(|bytes| *bytes <= available)
                .ok_or_else(|| Fault::new("Retained value microtask queue allocation exceeds storage allowance."))?;
            self.work(before.saturating_mul(slot))?;
            replacement = Some(next);
        }
        self.promise_retain(payload + added)?;
        if let Some(mut next) = replacement {
            next.append(&mut self.promises.jobs);
            self.promises.jobs = next;
        }
        let callback = match &job {
            Job::Thenable { then: Value::Function(id), .. } => Some(*id),
            Job::Reaction { handler: Some(id), .. } | Job::Callback(id) => Some(*id),
            _ => None,
        };
        let realm = match &job {
            Job::Reaction { handler: None, .. } => JobRealm::NoRealm,
            Job::Host(_) | Job::CancelledHost(_) | Job::MutationObservers | Job::Choices => JobRealm::Designated(None),
            Job::Await { frame, .. } => JobRealm::Designated(frame.realm()),
            Job::StreamIteration { output, .. } => JobRealm::Designated(self.objects[*output].realm),
            Job::StreamController { stream, .. } => JobRealm::Designated(self.objects[*stream].realm),
            _ => JobRealm::Designated(callback.map_or(self.active_realm, |id| self.function_realms[id])),
        };
        self.promises.jobs.push_back((realm, job));
        Ok(())
    }

    /// Lists whose choice was set show it from now on, or from the next
    /// microtask if options have left them.
    pub(super) fn update_choices(&mut self, host: &mut dyn Host) -> Result<(), Fault> {
        if !host.choices_noted() { return Ok(()); }
        self.copy_choices(false, host)?;
        if host.choices_noted() && !self.promises.jobs.iter().any(|(_, job)| matches!(job, Job::Choices)) { self.promise_enqueue(Job::Choices)?; }
        Ok(())
    }

    fn copy_choices(&mut self, all: bool, host: &mut dyn Host) -> Result<(), Fault> {
        let changes = host.update_choices(all);
        self.queue_parser_changes(changes.into_iter().map(super::NativeParserChange::Children), host).map_err(Fault::new)
    }

    pub(crate) fn finish_choices(&mut self, host: &mut dyn Host) -> Result<(), String> { self.update_choices(host).map_err(Fault::display) }

    pub(super) fn enqueue_mutation_observers(&mut self) -> Result<(), Fault> {
        self.promise_enqueue(Job::MutationObservers)
    }

    pub(super) fn enqueue_mutation_observers_first(&mut self) -> Result<(), Fault> {
        self.enqueue_mutation_observers()?;
        self.promises.jobs.rotate_right(1);
        Ok(())
    }

    pub(super) fn has_queued_observer_job(&self) -> bool { self.promises.jobs.iter().any(|(_, job)| matches!(job, Job::MutationObservers)) }

    pub(super) fn remove_mutation_observer_reservation(&mut self) -> Result<(), Fault> {
        if !self.promises.jobs.back().is_some_and(|(_, job)| matches!(job, Job::MutationObservers)) {
            return Err(Fault::new("MutationObserver microtask reservation lost its queue position."));
        }
        let (_, job) = self.promises.jobs.pop_back().unwrap();
        self.value_bytes -= job.payload_bytes();
        Ok(())
    }
    pub(super) fn prepare_host_microtask(&mut self,host:&mut dyn Host,object:u32,member:&str,args:&[Value],setter:bool)->Result<Option<u64>,Fault>{
        let ticket=host.prepare_native_microtask(object,member,args,setter).map_err(Fault::new)?;
        if let Some(id)=ticket {if let Err(error)=self.promise_enqueue(Job::Host(id)){
            host.cancel_native_microtask(id);
            return if host.optional_native_microtask(id){Ok(None)}else{Err(error)};
        }}
        Ok(ticket)
    }
    // A source mutation reserves its stable-state job before committing, but
    // load's already-queued native Promise settlements precede the later
    // selection procedure. Reposition the admitted slot without allocation.
    pub(super) fn defer_host_microtask_after_effects(&mut self,ticket:Option<u64>)->Result<(),Fault>{
        if let Some(id)=ticket {
            self.work(self.promises.jobs.len())?;
            let index=self.promises.jobs.iter().position(|(_,job)|matches!(job,Job::Host(ticket) if *ticket==id))
                .ok_or_else(||Fault::new("Native microtask reservation lost its queue position."))?;
            let entry=self.promises.jobs.remove(index).unwrap();
            self.promises.jobs.push_back(entry);
        }
        Ok(())
    }

    pub(super) fn finish_host_microtask(&mut self,host:&mut dyn Host,ticket:Option<u64>)->Result<(),Fault>{
        if let Some(id)=ticket {if !host.finish_native_microtask(id){
            // The operation can have queued other jobs after its reservation.
            let index=self.promises.jobs.iter().rposition(|(_,job)|matches!(job,Job::Host(ticket) if *ticket==id))
                .ok_or_else(||Fault::new("Native microtask reservation lost its queue position."))?;
            let (_,job)=self.promises.jobs.remove(index).unwrap();self.value_bytes-=job.payload_bytes();
        }}Ok(())
    }

    pub(super) fn promise_settle(&mut self, promise: usize, value: Value, reject: bool) -> Result<(), Fault> {
        self.step()?;
        self.promise_settle_admitted(promise, value, reject)
    }

    pub(super) fn stream_rejection_source(&self) -> ClassicErrorVisibility {
        self.active_classic_source.unwrap_or(ClassicErrorVisibility::DiagnosticOnly)
    }

    pub(super) fn reject_stream_promise(
        &mut self, promise: usize, reason: Value, source: ClassicErrorVisibility,
    ) -> Result<(), Fault> {
        self.step()?;
        self.settle_promise_with_source(promise, reason, Some(source.restrict(self.stream_rejection_source())))
    }

    pub(super) fn promise_settle_admitted(&mut self, promise: usize, value: Value, reject: bool) -> Result<(), Fault> {
        self.settle_promise_with_source(promise, value, reject.then(|| self.stream_rejection_source()))
    }

    fn settle_promise_with_source(
        &mut self, promise: usize, value: Value, rejection: Option<ClassicErrorVisibility>,
    ) -> Result<(), Fault> {
        if !matches!(
            self.objects[promise].promise.as_ref().unwrap().state,
            State::Pending
        ) {
            return Ok(());
        }
        if value.bytes() > self.limits.capacity.string_bytes {
            return Err(Fault::new(format!("String limit reached ({} KiB).", self.limits.capacity.string_bytes / 1024)));
        }
        self.promise_retain(value.bytes())?;
        self.unlink_transform_promise(promise);
        let rejection = rejection.map(|source| {
            if self.active_realm.is_some() || self.objects[promise].realm.is_some() {
                source.restrict(ClassicErrorVisibility::DiagnosticOnly)
            } else {
                source
            }
        });
        let data = self.objects[promise].promise.as_mut().unwrap();
        let reactions = std::mem::take(&mut data.reactions);
        data.state = if let Some(source) = rejection {
            data.rejection_source = source;
            data.reported |= source == ClassicErrorVisibility::Muted;
            if !data.handled && !data.reported {
                let slot = super::script_heap::slot(promise);
                let first = &mut self.promises.first_diagnostic_rejection;
                *first = Some(first.map_or(slot, |previous| previous.min(slot)));
            }
            State::Rejected(value.clone())
        } else {
            State::Fulfilled(value.clone())
        };
        self.promises.reactions -= reactions.len();
        let backing = reactions.capacity() * std::mem::size_of::<Reaction>();
        let mut remaining: usize = reactions.iter().map(Reaction::payload_bytes).sum();
        // Keep the old vector's capacity charged until its owning iterator is
        // dropped. Transfer payload ownership one observer at a time; failure
        // drops and refunds only the still-untransferred observers.
        let result: Result<(), Fault> = (|| {
            for reaction in reactions {
                let payload = reaction.payload_bytes();
                self.value_bytes -= payload;
                remaining -= payload;
                // A producer can settle before the retirement checkpoint runs.
                // Consult document lifetime before admitting an observer, even
                // when the transform's retirement sweep has not run yet.
                if self.inactive_transform_observer(&reaction) {
                    self.step()?;
                    continue;
                }
                self.promise_enqueue(reaction.into_job(value.clone(), rejection))?;
            }
            Ok(())
        })();
        self.value_bytes -= backing + remaining;
        result?;
        if rejection.is_some() {
            self.track_promise_rejection(promise)?;
        }
        Ok(())
    }

    fn can_notify_main_window_rejection(&self) -> bool {
        !self.promises.rejection_notifications_retired
            && self.browser_global.is_some() && self.active_realm.is_none()
            && self.active_classic_source == Some(ClassicErrorVisibility::Report)
    }

    fn track_promise_rejection(&mut self, promise: usize) -> Result<(), Fault> {
        let object = &self.objects[promise];
        let data = object.promise.as_ref().unwrap();
        if data.handled || data.defers_unpublished_rejection
            || data.rejection_source != ClassicErrorVisibility::Report
            || !self.can_notify_main_window_rejection()
        {
            return Ok(());
        }
        let pending = &self.promises.pending_rejections;
        let available = self.limits.heap.retained_values.saturating_sub(self.value_bytes);
        let growth = super::limits::prepare_retained_growth(pending, 1, available)?;
        let moved = if growth.added == 0 { 1 } else { pending.len().saturating_add(1) };
        self.work(moved.saturating_mul(std::mem::size_of::<usize>()))?;
        self.value_bytes += growth.added;
        let pending = &mut self.promises.pending_rejections;
        growth.commit(pending);
        pending.push(promise);
        self.objects[promise].promise.as_mut().unwrap().reported = true;
        Ok(())
    }

    fn track_promise_handled(&mut self, promise: usize) -> Result<(), Fault> {
        let data = self.objects[promise].promise.as_mut().unwrap();
        if !std::mem::take(&mut data.outstanding_rejection) || !self.can_notify_main_window_rejection() {
            return Ok(());
        }
        self.reserve_rejection_notifications(1)?;
        self.promises.rejection_notifications.push_back(RejectionNotification {
            promise, handled: true, ends_task: true, due: Instant::now(),
        });
        Ok(())
    }

    fn reserve_rejection_notifications(&mut self, additional: usize) -> Result<(), Fault> {
        let queue = &self.promises.rejection_notifications;
        let needed = queue.len().checked_add(additional)
            .ok_or_else(|| Fault::new("Promise rejection notification queue size overflow."))?;
        let before = queue.capacity();
        if needed <= before {
            return Ok(());
        }
        let slot = std::mem::size_of::<RejectionNotification>();
        let available = self.limits.heap.retained_values.saturating_sub(self.value_bytes);
        let growth = additional.max(before.max(4)).min(available / slot);
        let capacity = before.checked_add(growth).filter(|&capacity| capacity >= needed)
            .ok_or_else(|| Fault::new("Promise rejection notification queue exceeds retained storage."))?;
        self.work(needed.saturating_mul(slot))?;
        let mut replacement = VecDeque::new();
        replacement.try_reserve_exact(capacity)
            .map_err(|_| Fault::new("Could not reserve Promise rejection notifications."))?;
        let added = (replacement.capacity() - before).checked_mul(slot)
            .ok_or_else(|| Fault::new("Promise rejection notification queue backing overflow."))?;
        self.promise_retain(added)?;
        replacement.append(&mut self.promises.rejection_notifications);
        self.promises.rejection_notifications = replacement;
        Ok(())
    }

    fn publish_promise_rejections(&mut self) -> Result<(), Fault> {
        if self.promises.pending_rejections.is_empty() {
            return Ok(());
        }
        self.work(self.promises.pending_rejections.len())?;
        self.promises.pending_rejections.retain(|&promise| {
            !self.objects[promise].promise.as_ref().unwrap().handled
        });
        let count = self.promises.pending_rejections.len();
        if count == 0 {
            self.clear_pending_rejections();
            return Ok(());
        }
        self.reserve_rejection_notifications(count)?;
        let due = Instant::now();
        let pending = std::mem::take(&mut self.promises.pending_rejections);
        let bytes = pending.capacity() * std::mem::size_of::<usize>();
        let queue = &mut self.promises.rejection_notifications;
        for (index, promise) in pending.into_iter().enumerate() {
            queue.push_back(RejectionNotification {
                promise, handled: false, ends_task: index + 1 == count, due,
            });
        }
        self.value_bytes -= bytes;
        Ok(())
    }

    fn clear_pending_rejections(&mut self) {
        let pending = std::mem::take(&mut self.promises.pending_rejections);
        self.value_bytes -= pending.capacity() * std::mem::size_of::<usize>();
    }

    pub(crate) fn clear_rejection_notifications(&mut self) {
        self.clear_pending_rejections();
        let queue = std::mem::take(&mut self.promises.rejection_notifications);
        self.value_bytes -= queue.capacity() * std::mem::size_of::<RejectionNotification>();
        if std::mem::take(&mut self.promises.saw_outstanding_rejection) {
            for object in self.objects.iter_mut() {
                if let Some(data) = &mut object.promise {
                    data.outstanding_rejection = false;
                }
            }
        }
    }

    pub(crate) fn retire_rejection_notifications(&mut self) {
        self.promises.rejection_notifications_retired = true;
        self.clear_rejection_notifications();
    }

    pub(crate) fn rejection_notification_deadline(&self) -> Option<Instant> {
        self.promises.rejection_notifications.front().map(|entry| entry.due)
    }

    pub(crate) fn take_rejection_notification(&mut self, now: Instant) -> Option<RejectionNotification> {
        self.rejection_notification_deadline().filter(|due| *due <= now)?;
        let queue = &mut self.promises.rejection_notifications;
        let notification = queue.pop_front();
        if queue.is_empty() {
            self.value_bytes -= queue.capacity() * std::mem::size_of::<RejectionNotification>();
            *queue = VecDeque::new();
        }
        notification
    }

    pub(crate) fn rejection_notification_reason(&self, task: RejectionNotification) -> Option<&Value> {
        let data = self.objects.get(task.promise)?.promise.as_ref()?;
        match &data.state {
            State::Rejected(reason) if task.handled || !data.handled => Some(reason),
            _ => None,
        }
    }

    pub(crate) fn retain_outstanding_rejection(&mut self, promise: usize) {
        let data = self.objects[promise].promise.as_mut().unwrap();
        // A listener can add a handler synchronously during unhandledrejection.
        // This bit is weak and contributes no reachability edges.
        data.outstanding_rejection = !data.handled;
        self.promises.saw_outstanding_rejection |= data.outstanding_rejection;
    }

    pub(crate) fn rejection_notification_diagnostic(&self, promise: usize) -> String {
        let State::Rejected(reason) = &self.objects[promise].promise.as_ref().unwrap().state else {
            unreachable!("queued rejection owns a rejected Promise");
        };
        format!("Unhandled Promise rejection: {}", self.diagnostic_value(reason))
    }

    fn thenable_callable_source(
        &mut self,
        mut function: usize,
        receiver: &Value,
    ) -> Result<ClassicErrorVisibility, Fault> {
        // The genuine native then takes its authority from the adopted
        // Promise's rejection. Other native callables cannot confer that trust.
        if matches!(self.functions.get(function), Some(Function::Native(Builtin::Promise(Op::Then))))
            && self.function_realms[function].is_none()
            && matches!(receiver, Value::Object(id) if self.objects[*id].promise.is_some()
                && self.objects[*id].realm.is_none())
        {
            return Ok(ClassicErrorVisibility::Report);
        }
        loop {
            if self.function_realms.get(function).is_none_or(Option::is_some) {
                return Ok(ClassicErrorVisibility::DiagnosticOnly);
            }
            match self.functions.get(function) {
                Some(Function::Script { program, .. }) => return Ok(program.classic_visibility.get()),
                Some(Function::Bound(bound)) => {
                    function = bound.target;
                    self.step()?;
                }
                _ => return Ok(ClassicErrorVisibility::DiagnosticOnly),
            }
        }
    }

    pub(super) fn resolve_promise(
        &mut self,
        promise: usize,
        value: Value,
        host: &mut dyn Host,
    ) -> Result<(), Fault> {
        self.resolve_promise_observing_value(promise, value, host, &mut false)
    }

    // A native producer can reclaim a fresh result only until script can see
    // it or a promise or job takes ownership. Reaction enqueue can fail after
    // the promise already owns the result.
    pub(super) fn resolve_promise_observing_value(
        &mut self,
        promise: usize,
        value: Value,
        host: &mut dyn Host,
        observed: &mut bool,
    ) -> Result<(), Fault> {
        if !self.can_resolve_stream_promise(promise, host) {
            *observed = true;
            return Ok(());
        }
        if matches!(value, Value::Object(id) if id == promise) {
            let reason = self.error_object(
                "TypeError",
                Some("A Promise cannot resolve to itself.".into()),
            )?;
            return self.promise_settle(promise, reason, true);
        }
        let then = if let Value::Host(handle) = &value {
            if !host.promise_resolution_receiver(*handle) {
                return Err(Fault::new(
                    "Native host Promise assimilation is not enabled for this receiver.",
                ));
            }
            *observed = true;
            Some(self.read_reference(
                &super::Reference::Property(value.clone(), "then".into()),
                host,
            ))
        } else {
            Ordinary::from_value(&value).map(|object| {
                self.get_ordinary_property_observing_receiver(object, "then", &value, host, observed)
            })
        };
        if !self.can_resolve_stream_promise(promise, host) {
            *observed = true;
            return Ok(());
        }
        if let Some(then) = then {
            let then = match then {
                Ok(then) => then,
                Err(fault) => {
                    return self.with_promise_exception(fault, |runtime, reason| {
                        runtime.promise_settle(promise, reason, true)
                    });
                }
            };
            if matches!(then, Value::Function(_)) {
                self.promise_enqueue(Job::Thenable {
                    promise,
                    receiver: value,
                    then,
                    source_floor: self.active_classic_source
                        .filter(|source| *source != ClassicErrorVisibility::Report),
                })?;
                *observed = true;
                return Ok(());
            }
        }
        let object = match &value { Value::Object(id) => Some(*id), _ => None };
        let settled = self.promise_settle(promise, value, false);
        *observed |= matches!(
            &self.objects[promise].promise.as_ref().unwrap().state,
            State::Fulfilled(Value::Object(id)) if object == Some(*id)
        );
        settled
    }

    fn promise_resolve(
        &mut self,
        constructor: Value,
        value: Value,
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        self.promise_resolve_for_owner(constructor, value, None, host)
    }

    fn promise_resolve_for_owner(
        &mut self, constructor: Value, value: Value, transform: Option<usize>, host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        if let Value::Object(id) = value {
            if self.object(id)?.promise.is_some() {
                let actual = self.get_property_with_host(id, "constructor", host)?;
                if super::strict_equal(&constructor, &actual) {
                    return Ok(Value::Object(id));
                }
            }
        }
        let capability = self.new_promise_capability(constructor, host)?;
        let linked = transform.map(|transform| {
            let Value::Object(promise) = capability.promise else { unreachable!() };
            self.link_transform_promise(promise, transform);
            promise
        });
        let result = self.call_value(capability.resolve, &[value], Value::Undefined, host);
        if result.is_err() {
            if let Some(promise) = linked { self.retire_abandoned_stream_promise(promise); }
        }
        result?;
        Ok(capability.promise)
    }

    pub(super) fn promise_for_transform(
        &mut self, transform: usize, value: Value, host: &mut dyn Host,
    ) -> Result<usize, Fault> {
        let constructor = self.promises.constructor.ok_or_else(|| Fault::new("Missing intrinsic Promise constructor."))?;
        let Value::Object(promise) = self.promise_resolve_for_owner(Value::Function(constructor), value, Some(transform), host)?
        else { unreachable!() };
        Ok(promise)
    }

    fn promise_species(&mut self, receiver: &Value, host: &mut dyn Host) -> Result<Value, Fault> {
        let object = self.ordinary_required(receiver)?;
        let constructor = self.get_ordinary_property_with_host(object, "constructor", host)?;
        let default = Value::Function(self.promises.constructor.unwrap());
        if matches!(constructor, Value::Undefined) {
            return Ok(default);
        }
        if matches!(constructor, Value::Host(_)) {
            return Err(Fault::new(
                "Native host Promise species is not implemented.",
            ));
        }
        if Ordinary::from_value(&constructor).is_none() {
            return Err(Fault::exception(
                "TypeError",
                "Promise constructor property must be an object.",
            ));
        }
        let species = self.get_symbol_property(constructor, self.symbol_species.unwrap(), host)?;
        if matches!(species, Value::Null | Value::Undefined) {
            return Ok(default);
        }
        if !self.from_constructor(&species)? {
            return Err(Fault::exception(
                "TypeError",
                "Promise species must be a constructor.",
            ));
        }
        Ok(species)
    }

    // No author code runs here. On refusal, all retained state belongs to
    // the newly staged Promises and their unpublished reaction storage.
    pub(super) fn prepare_stream_iteration<T>(
        &mut self, prepare: impl FnOnce(&mut Self) -> Result<T, Fault>,
    ) -> Result<T, Fault> {
        self.stage_stream_values(|runtime, retain| {
            let result = prepare(runtime);
            *retain = result.is_ok();
            result
        })
    }

    // Rollback is permitted until existing state changes or author code
    // can observe a staged value.
    pub(super) fn stage_stream_values<T>(
        &mut self, stage: impl FnOnce(&mut Self, &mut bool) -> Result<T, Fault>,
    ) -> Result<T, Fault> {
        let (count, reactions) = (self.promises.count, self.promises.reactions);
        self.stage_native_values(|runtime, retain| {
            let result = stage(runtime, retain);
            if !*retain {
                runtime.promises.count = count;
                runtime.promises.reactions = reactions;
            }
            result
        })
    }

    // Both ends are known native Promise identities. This never looks up
    // species or then, and only the outward iterator record is assimilated.
    pub(super) fn observe_stream_iteration(
        &mut self, promise: usize, output: usize, action: StreamIterationReaction,
    ) -> Result<(), Fault> {
        self.observe_promise(promise, Reaction::StreamIteration { output, action })
    }

    pub(super) fn unlink_stream_native_observer(&mut self, promise: usize, output: usize) {
        let data = self.objects[promise].promise.as_mut().unwrap();
        let before = data.reactions.len();
        data.reactions.retain(|reaction| !matches!(reaction,
            Reaction::StreamIteration {
                output: owner,
                action: StreamIterationReaction::Pipe(..) | StreamIterationReaction::Tee(_),
            }
                if *owner == output
        ));
        self.promises.reactions -= before - data.reactions.len();
        if data.reactions.is_empty() {
            self.value_bytes -= data.reaction_storage_bytes();
            data.reactions = Vec::new();
        }
    }

    pub(super) fn enqueue_pipe_shutdown(&mut self, output: usize) -> Result<(), Fault> {
        self.promise_enqueue(Job::StreamIteration {
            output,
            action: StreamIterationReaction::Pipe(super::fetch_body_stream::PipeStep::Signal, None),
            value: Value::Undefined,
            rejection: None,
        })
    }

    pub(super) fn enqueue_readable_tee_start(&mut self, reader: usize, failed: Option<usize>) -> Result<(), Fault> {
        use super::fetch_body_stream::TeeStep;
        let (step, value, rejection) = if let Some(closed) = failed {
            let State::Rejected(reason) = &self.objects[closed].promise.as_ref().unwrap().state else { unreachable!() };
            let bytes = reason.bytes();
            self.fetch_body_room(bytes)?;
            self.work_as(bytes, WorkKind::ValueCopy)?;
            let data = self.objects[closed].promise.as_ref().unwrap();
            let State::Rejected(reason) = &data.state else { unreachable!() };
            (TeeStep::SourceClosed, reason.clone(), Some(data.rejection_source))
        } else {
            (TeeStep::Start, Value::Undefined, None)
        };
        self.promise_enqueue(Job::StreamIteration {
            output: reader,
            action: StreamIterationReaction::Tee(step),
            value,
            rejection,
        })
    }

    pub(super) fn observe_stream_controller(
        &mut self, promise: usize, stream: usize, action: ControllerStep,
    ) -> Result<(), Fault> {
        self.observe_promise(promise, Reaction::StreamController { stream, action })
    }

    pub(super) fn schedule_transform_observer_cleanup(
        &mut self, start: Option<usize>,
        observations: [Option<(usize, usize)>; 2],
    ) {
        for promise in start.into_iter().chain(observations.into_iter().flatten().map(|(promise, _)| promise)) {
            let data = self.objects[promise].promise.as_mut().unwrap();
            if !data.reactions.is_empty() && matches!(data.transform_observer_cleanup, TransformObserverCleanup::Unqueued) {
                let next = self.promises.transform_observer_cleanup.replace(promise);
                data.transform_observer_cleanup = TransformObserverCleanup::Queued(next);
            }
        }
    }

    fn inactive_transform_observer(&self, reaction: &Reaction) -> bool {
        match reaction {
            Reaction::StreamIteration { action: StreamIterationReaction::Transform(_, owner), .. }
            | Reaction::StreamIteration { action: StreamIterationReaction::TransformCancel(owner), .. }
            | Reaction::StreamController { action: ControllerStep::TransformStart, stream: owner } => {
                self.transform_stream_inactive(*owner)
            }
            Reaction::Then { transform: Some(owner), .. } => self.transform_stream_inactive(*owner),
            _ => false,
        }
    }

    fn flush_transform_observer_cleanup(&mut self) -> Result<(), Fault> {
        // More than one retiring transform may observe the same author Promise.
        // Visit each affected producer once and charge for its full reaction list.
        while let Some(promise) = self.promises.transform_observer_cleanup {
            let data = self.objects[promise].promise.as_ref().unwrap();
            self.work(data.reactions.len().saturating_add(1))?;
            let data = self.objects[promise].promise.as_mut().unwrap();
            let TransformObserverCleanup::Queued(next) = std::mem::replace(
                &mut data.transform_observer_cleanup, TransformObserverCleanup::Unqueued,
            ) else { unreachable!() };
            self.promises.transform_observer_cleanup = next;
            let before = data.reactions.len();
            let mut reactions = std::mem::take(&mut data.reactions);
            reactions.retain(|reaction| !self.inactive_transform_observer(reaction));
            self.promises.reactions -= before - reactions.len();
            if reactions.is_empty() {
                self.value_bytes -= reactions.capacity() * std::mem::size_of::<Reaction>();
            } else {
                self.objects[promise].promise.as_mut().unwrap().reactions = reactions;
            }
        }
        Ok(())
    }

    pub(super) fn stream_callback_promise(
        &mut self, result: Result<Value, Fault>, host: &mut dyn Host,
    ) -> Result<usize, Fault> {
        let completion = result.and_then(|value| self.promise_for_await(value, host));
        self.complete_stream_callback_promise(completion)
    }

    pub(super) fn complete_stream_callback_promise(&mut self, completion: Result<usize, Fault>) -> Result<usize, Fault> {
        match completion {
            Ok(promise) => Ok(promise),
            Err(error) => {
                let source = error.classic_visibility.unwrap_or_else(|| self.stream_rejection_source());
                self.with_promise_exception(error, |runtime, reason| {
                    let promise = runtime.new_stream_reader_promise(false)?;
                    runtime.mark_stream_closed_handled(promise);
                    runtime.reject_stream_promise(promise, reason, source)?;
                    Ok(promise)
                })
            }
        }
    }

    pub(super) fn observe_writable_sink(
        &mut self, promise: usize, stream: usize, step: super::writable_stream::Step,
    ) -> Result<(), Fault> {
        self.observe_stream_controller(promise, stream, ControllerStep::Writable(step))
    }

    pub(super) fn forward_stream_cancellation(
        &mut self, promise: usize, output: usize,
    ) -> Result<(), Fault> {
        let data = self.objects[promise].promise.as_ref().unwrap();
        let rejection = data.rejection_source;
        match &data.state {
            State::Pending => self.observe_stream_iteration(promise, output, StreamIterationReaction::Forward),
            State::Fulfilled(_) => self.promise_settle(output, Value::Undefined, false),
            State::Rejected(reason) => {
                let reason = self.copy_value(&reason.clone())?;
                self.mark_stream_closed_handled(promise);
                self.with_promise_exception(rejection_fault(reason, rejection), |runtime, reason| {
                    runtime.promise_settle(output, reason, true)
                })
            }
        }
    }

    fn promise_then(
        &mut self,
        receiver: Value,
        args: &[Value],
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let Value::Object(promise) = receiver else {
            return Err(Fault::exception(
                "TypeError",
                "Promise.then requires a Promise receiver.",
            ));
        };
        if self.object(promise)?.promise.is_none() {
            return Err(Fault::exception(
                "TypeError",
                "Promise.then requires a Promise receiver.",
            ));
        }
        // Only the engine's direct intrinsic-then call may own its discarded
        // result. Consume the context before a species getter can reenter.
        let observation = self.promises.transform_then.take().filter(|observation| {
            observation.producer == promise
                && matches!(args.first(), Some(Value::Function(id)) if *id == observation.fulfill)
                && matches!(args.get(1), Some(Value::Function(id)) if *id == observation.reject)
        });
        let constructor = self.promise_species(&Value::Object(promise), host)?;
        let transform = observation.filter(|_| matches!(constructor, Value::Function(id)
            if matches!(self.functions.get(id), Some(Function::Native(Builtin::Promise(Op::Constructor))))))
            .map(|observation| observation.owner);
        let capability = self.new_promise_capability(constructor, host)?;
        let returned = capability.promise.clone();
        if transform.is_some_and(|owner| self.transform_stream_inactive(owner)) {
            let Value::Object(result) = returned else { unreachable!() };
            self.retire_abandoned_stream_promise(result);
            self.mark_stream_closed_handled(promise);
            self.track_promise_handled(promise)?;
            return Ok(Value::Object(result));
        }
        let fulfill = args.first().and_then(|value| match value {
            Value::Function(id) => Some(*id),
            _ => None,
        });
        let reject_handler = args.get(1).and_then(|value| match value {
            Value::Function(id) => Some(*id),
            _ => None,
        });
        let observed = self.observe_promise(promise, Reaction::Then {
            capability, fulfill, reject: reject_handler, transform,
        });
        if let Some(owner) = transform {
            let Value::Object(result) = returned else { unreachable!() };
            if observed.is_ok() {
                self.link_transform_promise(result, owner);
                self.objects[result].promise.as_mut().unwrap().stream_transform.as_mut().unwrap().producer = Some(promise);
            } else {
                self.retire_abandoned_stream_promise(result);
            }
        }
        observed?;
        Ok(returned)
    }

    fn promise_invoke_then(
        &mut self,
        receiver: Value,
        args: &[Value],
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let then = self.read_reference(
            &super::Reference::Property(receiver.clone(), "then".into()),
            host,
        )?;
        self.call_value(then, args, receiver, host)
    }

    fn promise_finally(
        &mut self,
        receiver: Value,
        args: &[Value],
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        self.ordinary_required(&receiver)?;
        let constructor = self.promise_species(&receiver, host)?;
        let callback = args.first().unwrap_or(&Value::Undefined);
        if let Value::Function(handler) = callback {
            let Value::Function(constructor) = constructor else {
                unreachable!()
            };
            let fulfill = self.promise_function(Closure::Finally {
                handler: *handler,
                constructor,
                reject: false,
            })?;
            let reject = self.promise_function(Closure::Finally {
                handler: *handler,
                constructor,
                reject: true,
            })?;
            self.promise_invoke_then(receiver, &[fulfill, reject], host)
        } else {
            self.promise_invoke_then(receiver, &[callback.clone(), callback.clone()], host)
        }
    }

    fn initialize_aggregate_error(&mut self) -> Result<(), Fault> {
        let constructor =
            self.native_function(Builtin::Promise(Op::AggregateError), "AggregateError")?;
        let constructor_object = self.ordinary_id(self.ordinary_required(&constructor)?)?;
        let error = self.binding_value(self.global_environment, "Error")?;
        self.objects[constructor_object].prototype = Ordinary::from_value(&error);
        self.put_binding(
            self.global_environment,
            "AggregateError".into(),
            Some(constructor),
            Declaration::Var,
            false,
        )?;
        let prototype = self.new_object(None)?;
        self.objects[prototype].prototype = self
            .error_prototypes
            .get("Error")
            .copied()
            .map(Ordinary::Object);
        self.error_prototypes.insert("AggregateError", prototype);
        self.constructor_prototype("AggregateError", Value::Object(prototype))?;
        self.store_property(
            prototype,
            "name".into(),
            Value::String("AggregateError".into()),
            Some((false, true, true)),
        )?;
        self.store_property(
            prototype,
            "message".into(),
            Value::String(String::new()),
            Some((false, true, true)),
        )
    }

    pub(super) fn construct_aggregate_error(
        &mut self, args: &[Value], new_target: Option<usize>, host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        self.check_native_call_stack("Function call")?;
        self.call_depth += 1;
        let result = self.aggregate_error_constructor(args, new_target, host);
        self.call_depth -= 1;
        result
    }

    fn aggregate_error_constructor(
        &mut self,
        args: &[Value],
        new_target: Option<usize>,
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        // The Error and its errors array remain unpublished while cause and
        // iterator callbacks run. Restore this protection on every exit.
        let marker = self.inhibit_transient_collection();
        let result = self.aggregate_error_constructor_unpublished(args, new_target, host);
        self.restore_transient_marker(marker);
        result
    }

    fn aggregate_error_constructor_unpublished(
        &mut self,
        args: &[Value],
        new_target: Option<usize>,
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let error = self.construct_error("AggregateError", args.get(1..).unwrap_or(&[]), new_target, host)?;
        let Value::Object(error_id) = error else {
            unreachable!()
        };
        let source = args.first().unwrap_or(&Value::Undefined);
        let method = self.iterator_method(source, host)?.ok_or_else(|| {
            Fault::exception("TypeError", "AggregateError errors must be iterable.")
        })?;
        let mut iterator = self.iterator_from_method(source.clone(), method, host)?;
        let values = self.new_object(Some(0))?;
        let mut index = 0;
        while let Some(value) = self.iterator_next(&mut iterator, host)? {
            self.store_property(values, index.to_string(), value, Some((true, true, true)))?;
            index += 1;
        }
        self.store_property(
            error_id,
            "errors".into(),
            Value::Object(values),
            Some((false, true, true)),
        )?;
        Ok(error)
    }

    fn promise_combinator(
        &mut self,
        op: Op,
        constructor: Value,
        source: &Value,
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let capability = self.new_promise_capability(constructor.clone(), host)?;
        let result = (|| {
            let ordinary = self.ordinary_required(&constructor)?;
            let resolve = self.get_ordinary_property_with_host(ordinary, "resolve", host)?;
            if !matches!(resolve, Value::Function(_)) {
                return Err(Fault::exception(
                    "TypeError",
                    "Promise constructor resolve property must be callable.",
                ));
            }
            let method = self.iterator_method(source, host)?.ok_or_else(|| {
                Fault::exception("TypeError", "Promise combinator requires an iterable.")
            })?;
            let mut iterator = self.iterator_from_method(source.clone(), method, host)?;
            let consumed = self.perform_promise_combinator(
                op,
                &constructor,
                &resolve,
                &capability,
                &mut iterator,
                host,
            );
            self.iterator_close(&mut iterator, consumed, host)
        })();
        if let Err(error) = result {
            self.reject_promise_exception(capability.reject.clone(), error, host)?;
        }
        Ok(capability.promise)
    }

    fn perform_promise_combinator(
        &mut self,
        op: Op,
        constructor: &Value,
        resolve: &Value,
        capability: &Capability,
        iterator: &mut super::iterator_protocol::Record,
        host: &mut dyn Host,
    ) -> Result<(), Fault> {
        let group = if matches!(op, Op::Race) {
            None
        } else {
            #[cfg(test)]
            if self.limits.test_entry_arenas && self.promises.groups.len() >= self.limits.capacity.promises {
                return Err(Fault::new(format!("Promise combinator state limit reached ({}).", self.limits.capacity.promises)));
            }
            let growth = super::limits::prepare_retained_growth(&self.promises.groups, 1,
                self.limits.heap.retained_values.saturating_sub(self.value_bytes))?;
            self.work(std::mem::size_of::<Group>().saturating_mul(if growth.added == 0 { 1 } else { self.promises.groups.len().saturating_add(1) }))?;
            self.value_bytes += growth.added;
            growth.commit(&mut self.promises.groups);
            let values = self.new_object(Some(0))?;
            let group = self.promises.groups.len();
            let kind = match op {
                Op::All => GroupKind::All,
                Op::AllSettled => GroupKind::AllSettled,
                Op::Any => GroupKind::Any,
                _ => unreachable!(),
            };
            self.promises.groups.push(Group {
                capability: capability.clone(),
                kind,
                values,
                remaining: 1,
                rejection_source: self.active_classic_source
                    .unwrap_or(ClassicErrorVisibility::DiagnosticOnly),
            });
            Some(group)
        };
        let mut index = 0;
        while let Some(value) = self.iterator_next(iterator, host)? {
            self.step()?;
            if let Some(group) = group {
                let values = self.promises.groups[group].values;
                self.store_property(
                    values,
                    index.to_string(),
                    Value::Undefined,
                    Some((true, true, true)),
                )?;
            }
            let next = self.call_value(resolve.clone(), &[value], constructor.clone(), host)?;
            let (fulfill, reject) = if let Some(group) = group {
                #[cfg(test)]
                if self.limits.test_entry_arenas && self.promises.elements.len() >= self.limits.capacity.promises {
                    return Err(Fault::new(
                        format!("Promise combinator element limit reached ({}).", self.limits.capacity.promises),
                    ));
                }
                let growth = super::limits::prepare_retained_growth(&self.promises.elements, 1,
                    self.limits.heap.retained_values.saturating_sub(self.value_bytes))?;
                self.work(std::mem::size_of::<Element>().saturating_mul(if growth.added == 0 { 1 } else { self.promises.elements.len().saturating_add(1) }))?;
                self.value_bytes += growth.added;
                growth.commit(&mut self.promises.elements);
                let element = self.promises.elements.len();
                self.promises.elements.push(Element {
                    group,
                    index,
                    called: false,
                });
                let callbacks = match self.promises.groups[group].kind {
                    GroupKind::All => (
                        self.promise_function(Closure::Element {
                            element,
                            reject: false,
                        })?,
                        capability.reject.clone(),
                    ),
                    GroupKind::Any => (
                        capability.resolve.clone(),
                        self.promise_function(Closure::Element {
                            element,
                            reject: true,
                        })?,
                    ),
                    GroupKind::AllSettled => (
                        self.promise_function(Closure::Element {
                            element,
                            reject: false,
                        })?,
                        self.promise_function(Closure::Element {
                            element,
                            reject: true,
                        })?,
                    ),
                };
                self.promises.groups[group].remaining += 1;
                callbacks
            } else {
                (capability.resolve.clone(), capability.reject.clone())
            };
            self.promise_invoke_then(next, &[fulfill, reject], host)?;
            index += 1;
        }
        if let Some(group) = group {
            self.promise_group_complete_one(group, host)?;
        }
        Ok(())
    }

    fn promise_element(
        &mut self,
        element: usize,
        reject: bool,
        mut value: Value,
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        if self.promises.elements[element].called {
            return Ok(Value::Undefined);
        }
        self.promises.elements[element].called = true;
        let element = &self.promises.elements[element];
        let (group, index) = (element.group, element.index);
        if matches!(self.promises.groups[group].kind, GroupKind::AllSettled) {
            let object = self.new_object(None)?;
            self.store_property(
                object,
                "status".into(),
                Value::String(if reject { "rejected" } else { "fulfilled" }.into()),
                Some((true, true, true)),
            )?;
            self.store_property(
                object,
                if reject { "reason" } else { "value" }.into(),
                value,
                Some((true, true, true)),
            )?;
            value = Value::Object(object);
        }
        let values = self.promises.groups[group].values;
        self.store_property(values, index.to_string(), value, Some((true, true, true)))?;
        let state = &mut self.promises.groups[group];
        if matches!(state.kind, GroupKind::Any) {
            // The aggregate exposes every accepted reason in input order.
            let source = self.active_classic_source.unwrap_or(ClassicErrorVisibility::DiagnosticOnly);
            state.rejection_source = state.rejection_source.restrict(source);
        }
        self.promise_group_complete_one(group, host)
    }

    fn promise_group_complete_one(
        &mut self,
        group: usize,
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let group = &mut self.promises.groups[group];
        group.remaining -= 1;
        if group.remaining != 0 {
            return Ok(Value::Undefined);
        }
        let value = Value::Object(group.values);
        let reject = matches!(group.kind, GroupKind::Any);
        let callback = if reject {
            group.capability.reject.clone()
        } else {
            group.capability.resolve.clone()
        };
        if !reject {
            return self.call_value(callback, &[value], Value::Undefined, host);
        }
        let source = group.rejection_source;
        let previous = self.enter_classic_source(source);
        let result = (|| {
            let error =
                self.error_object("AggregateError", Some("All promises were rejected".into()))?;
            let Value::Object(id) = error else {
                unreachable!()
            };
            self.store_property(id, "errors".into(), value, Some((false, true, true)))?;
            self.call_value(callback, &[error], Value::Undefined, host)
        })();
        self.active_classic_source = previous;
        result
    }

    pub(super) fn promise_builtin(
        &mut self,
        op: Op,
        args: &[Value],
        receiver: Value,
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        self.check_native_call_stack("Function call")?;
        self.call_depth += 1;
        let result = (|| {
            let value = args.first().unwrap_or(&Value::Undefined);
            match op {
                Op::Constructor => Err(Fault::exception(
                    "TypeError",
                    "Promise constructor requires new.",
                )),
                Op::Try => {
                    if Ordinary::from_value(&receiver).is_none() {
                        return Err(Fault::exception(
                            "TypeError",
                            "Promise.try receiver must be an object.",
                        ));
                    }
                    // Current ECMA262 calls the callback before NewPromiseCapability
                    // and uses PromiseResolve for its normal completion. Node24's
                    // older ordering/identity behavior is recorded separately.
                    match self.call_value(
                        value.clone(),
                        args.get(1..).unwrap_or(&[]),
                        Value::Undefined,
                        host,
                    ) {
                        Ok(value) => self.promise_resolve(receiver, value, host),
                        Err(error) => self.with_promise_exception(error, |runtime, reason| {
                            let capability = runtime.new_promise_capability(receiver, host)?;
                            runtime.call_value(capability.reject, &[reason], Value::Undefined, host)?;
                            Ok(capability.promise)
                        }),
                    }
                }
                Op::Resolve => {
                    if Ordinary::from_value(&receiver).is_none() {
                        return Err(Fault::exception(
                            "TypeError",
                            "Promise.resolve receiver must be an object.",
                        ));
                    }
                    self.promise_resolve(receiver, value.clone(), host)
                }
                Op::Reject => {
                    let capability = self.new_promise_capability(receiver, host)?;
                    self.call_value(capability.reject, &[value.clone()], Value::Undefined, host)?;
                    Ok(capability.promise)
                }
                Op::Then => self.promise_then(receiver, args, host),
                Op::Catch => {
                    self.promise_invoke_then(receiver, &[Value::Undefined, value.clone()], host)
                }
                Op::Finally => self.promise_finally(receiver, args, host),
                Op::Species => Ok(receiver),
                Op::All | Op::Race | Op::AllSettled | Op::Any => {
                    self.promise_combinator(op, receiver, value, host)
                }
                Op::WithResolvers => {
                    let capability = self.new_promise_capability(receiver, host)?;
                    let result = self.new_object(None)?;
                    for (name, value) in [
                        ("promise", capability.promise),
                        ("resolve", capability.resolve),
                        ("reject", capability.reject),
                    ] {
                        self.store_property(result, name.into(), value, Some((true, true, true)))?;
                    }
                    Ok(Value::Object(result))
                }
                Op::AggregateError => self.aggregate_error_constructor(args, None, host),
                Op::QueueMicrotask => {
                    let Value::Function(callback) = value else {
                        return Err(Fault::exception(
                            "TypeError",
                            "queueMicrotask callback must be callable.",
                        ));
                    };
                    self.promise_enqueue(Job::Callback(*callback))?;
                    Ok(Value::Undefined)
                }
            }
        })();
        self.call_depth -= 1;
        result
    }

    pub(super) fn promise_closure_call(
        &mut self,
        closure: Closure,
        args: &[Value],
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        self.check_native_call_stack("Function call")?;
        self.call_depth += 1;
        let result = (|| {
            let value = args.first().unwrap_or(&Value::Undefined);
            match closure {
                Closure::Resolve { pair, reject } => {
                    if self.promises.pairs[pair].used {
                        return Ok(Value::Undefined);
                    }
                    self.promises.pairs[pair].used = true;
                    let data = &self.promises.pairs[pair];
                    let (promise, source_floor) = (data.promise, data.source_floor);
                    if !self.can_resolve_stream_promise(promise, host) {
                        return Ok(Value::Undefined);
                    }
                    let previous = match source_floor {
                        Some(source) => self.enter_classic_source(source),
                        None => self.active_classic_source,
                    };
                    let result = if reject {
                        self.promise_settle(promise, value.clone(), true)
                    } else {
                        self.resolve_promise(promise, value.clone(), host)
                    };
                    self.active_classic_source = previous;
                    result.map(|_| Value::Undefined)
                }
                Closure::Capture { slot } => {
                    let data = &self.promises.capabilities[slot];
                    if data
                        .resolve
                        .as_ref()
                        .is_some_and(|value| !matches!(value, Value::Undefined))
                        || data
                            .reject
                            .as_ref()
                            .is_some_and(|value| !matches!(value, Value::Undefined))
                    {
                        return Err(Fault::exception(
                            "TypeError",
                            "Promise capability executor called more than once.",
                        ));
                    }
                    let resolve = value.clone();
                    let reject = args.get(1).cloned().unwrap_or(Value::Undefined);
                    self.promise_retain(resolve.bytes() + reject.bytes())?;
                    self.promises.capabilities[slot] = CapabilitySlot {
                        resolve: Some(resolve),
                        reject: Some(reject),
                    };
                    Ok(Value::Undefined)
                }
                Closure::Finally {
                    handler,
                    constructor,
                    reject,
                } => {
                    let result =
                        self.call_value(Value::Function(handler), &[], Value::Undefined, host)?;
                    let promise =
                        self.promise_resolve(Value::Function(constructor), result, host)?;
                    let callback = self.promise_function(Closure::FinallyValue {
                        value: value.clone(),
                        rejection: reject.then_some(
                            self.active_classic_source.unwrap_or(ClassicErrorVisibility::DiagnosticOnly),
                        ),
                    })?;
                    self.promise_invoke_then(promise, &[callback], host)
                }

                Closure::Element { element, reject } => {
                    self.promise_element(element, reject, value.clone(), host)
                }
                Closure::FinallyValue { value, rejection } => {
                    self.work(value.bytes())?;
                    if let Some(source) = rejection {
                        Err(rejection_fault(value, source))
                    } else {
                        Ok(value)
                    }
                }
            }
        })();
        self.call_depth -= 1;
        result
    }

    fn run_promise_job(&mut self, realm: JobRealm, job: Job, host: &mut dyn Host) -> Result<(), Fault> {
        // The queue no longer owns this job. Publish its fields before any
        // handler runs; permanent Promise roots alone do not cover these Values.
        let marker = self.transient_marker();
        let ticket = match &job { Job::Host(ticket) => Some(*ticket), _ => None };
        let report_reaction = matches!(realm, JobRealm::Designated(None)) && matches!(&job, Job::Reaction { .. });
        let mut retained = job.payload_bytes();
        let result = (|| {
            use super::function_reachability::Edge;
            match &job {
                Job::Host(_) | Job::CancelledHost(_) | Job::MutationObservers | Job::Choices => {},
                Job::Callback(function) => self.push_transient_root(Edge::Function(*function))?,
                Job::Await { frame, value, .. } => {
                    let mut registered = Ok(());
                    frame.reachability_edges(&mut |edge| {
                        if registered.is_ok() { registered = self.push_transient_root(edge); }
                    });
                    registered?;
                    self.push_transient_value(value)?;
                }
                Job::Thenable { promise, receiver, then, .. } => {
                    self.push_transient_root(Edge::Object(*promise))?;
                    self.push_transient_value(receiver)?;
                    self.push_transient_value(then)?;
                }
                Job::StreamController { stream, value, .. } => {
                    self.push_transient_root(Edge::Object(*stream))?;
                    self.push_transient_value(value)?;
                }
                Job::StreamIteration { output, action, value, .. } => {
                    self.push_transient_root(Edge::Object(*output))?;
                    let mut registered = Ok(());
                    action.reachability_edges(&mut |edge| {
                        if registered.is_ok() { registered = self.push_transient_root(edge); }
                    });
                    registered?;
                    self.push_transient_value(value)?;
                }
                Job::Reaction { capability, handler, value, .. } => {
                    self.push_transient_value(&capability.promise)?;
                    self.push_transient_value(&capability.resolve)?;
                    self.push_transient_value(&capability.reject)?;
                    if let Some(function) = handler { self.push_transient_root(Edge::Function(*function))?; }
                    self.push_transient_value(value)?;
                }
            }
            // Transfer the activation reservation to the await driver. Other
            // job payload stays owned across every author callback and failure.
            if let Job::Await { frame, .. } = &job {
                let bytes = frame.retained_bytes();
                self.value_bytes -= bytes;
                retained -= bytes;
            }
            self.transient_roots.active_job_registrations += 1;
            let result = match realm {
                JobRealm::NoRealm => self.run_promise_job_registered(job, host),
                JobRealm::Designated(realm) => self.with_intrinsic_realm(realm, |runtime| {
                    runtime.run_promise_job_registered(job, host)
                }),
            };
            self.transient_roots.active_job_registrations -= 1;
            result
        })();
        self.restore_transient_marker(marker);
        self.value_bytes -= retained;
        if result.is_err() {
            if let Some(ticket) = ticket { host.cancel_native_microtask(ticket); }
        }
        if report_reaction {
            // The reaction's execution and reservations have ended before
            // the report runs author listeners in the designated main Window.
            result.or_else(|fault| self.finish_main_microtask_exception(fault, host))
        } else {
            result
        }
    }

    fn finish_main_microtask_exception(&mut self, fault: Fault, host: &mut dyn Host) -> Result<(), Fault> {
        let visibility = fault.classic_visibility.unwrap_or(ClassicErrorVisibility::DiagnosticOnly);
        let visibility = self.active_classic_source.map_or(visibility, |source| visibility.restrict(source));
        if fault.exception.is_none() || self.active_realm.is_some() || self.browser_global.is_none()
            || visibility == ClassicErrorVisibility::DiagnosticOnly
            || self.report_classic_exception(&fault, visibility, host)?
        {
            return Err(fault);
        }
        Ok(())
    }

    fn run_promise_job_registered(&mut self, job: Job, host: &mut dyn Host) -> Result<(), Fault> {
        self.step()?;
        match job {
            Job::Host(ticket)=>{host.run_native_microtask(ticket).map_err(Fault::new)?;}
            Job::CancelledHost(_) => return Err(Fault::new("Cancelled native microtask reached execution.")),
            Job::MutationObservers => self.notify_mutation_observers(host)?,
            Job::Choices => self.copy_choices(true, host)?,
            Job::Await { frame, value, rejection } => self.resume_await_body(frame, value, rejection, host)?,
            Job::StreamController { stream, action, value, rejection } => {
                let rejection = rejection.map(|source| (value, source));
                match action {
                    ControllerStep::Writable(step) => self.continue_writable_sink(stream, step, rejection, host)?,
                    ControllerStep::TransformStart => self.start_transform_endpoints(stream, rejection, host)?,
                    ControllerStep::TransformWake => self.wake_transform_stream(stream, host)?,
                    _ => self.continue_programmable_readable_stream(stream, action, rejection, host)?,
                }
            }
            Job::StreamIteration { output, action, value, rejection } => {
                if let StreamIterationReaction::Pipe(step, promise) = action {
                    return self.run_stream_pipe_reaction(step, output, promise, value, rejection, host);
                }
                if let StreamIterationReaction::Tee(step) = action {
                    return self.run_stream_tee_reaction(step, output, value, rejection, host);
                }
                if let Err(fault) = self.run_stream_iteration_reaction(action, output, value, rejection, host) {
                    let source = fault.classic_visibility.unwrap_or_else(|| self.stream_rejection_source());
                    self.with_promise_exception(fault, |runtime, reason| {
                        runtime.reject_stream_promise(output, reason, source)
                    })?;
                }
            }
            Job::Callback(function) => {
                if let Err(fault) = self.call_value(Value::Function(function), &[], Value::Undefined, host) {
                    self.finish_main_microtask_exception(fault, host)?;
                }
            }
            Job::Thenable {
                promise,
                receiver,
                then,
                source_floor,
            } => {
                if !self.can_resolve_stream_promise(promise, host) {
                    return Ok(());
                }
                let Value::Function(callable) = then else {
                    unreachable!("thenable jobs require a callable");
                };
                let callable_source = self.thenable_callable_source(callable, &receiver)?;
                let source = source_floor.map_or(callable_source, |origin| origin.restrict(callable_source));
                let source_floor = (source != ClassicErrorVisibility::Report).then_some(source);
                // Preserve both sources when a thenable saves its resolving
                // functions and calls them after the callback has unwound.
                let previous = match source_floor {
                    Some(source) => self.enter_classic_source(source),
                    None => self.active_classic_source,
                };
                let result = (|| {
                    let (resolve, reject) = self.resolving_pair(promise, source_floor)?;
                    let observation = if matches!(self.functions.get(callable),
                        Some(Function::Native(Builtin::Promise(Op::Then))))
                    {
                        match (&receiver, &resolve, &reject, self.objects[promise].promise.as_ref().unwrap().stream_transform) {
                            (Value::Object(producer), Value::Function(fulfill), Value::Function(reject), Some(owner)) => {
                                Some(TransformThen { producer: *producer, fulfill: *fulfill, reject: *reject, owner: owner.transform })
                            }
                            _ => None,
                        }
                    } else {
                        None
                    };
                    let previous = std::mem::replace(&mut self.promises.transform_then, observation);
                    let called = self.call_value(Value::Function(callable), &[resolve, reject.clone()], receiver, host);
                    self.promises.transform_then = previous;
                    if let Err(error) = called {
                        self.reject_promise_exception(reject, error, host)?;
                    }
                    Ok(())
                })();
                self.active_classic_source = previous;
                result?;
            }
            Job::Reaction {
                capability,
                handler,
                value,
                rejection,
            } => {
                let completion = if let Some(handler) = handler {
                    // Internal Promise handlers can forward the value without
                    // an author observing it, for example Promise combinators.
                    let source = match rejection {
                        Some(source) if matches!(self.functions.get(handler), Some(Function::Promise(_))) =>
                            self.enter_classic_source(source),
                        _ => self.active_classic_source,
                    };
                    let result = self.call_value(Value::Function(handler), &[value], Value::Undefined, host);
                    self.active_classic_source = source;
                    result
                } else if let Some(source) = rejection {
                    Err(rejection_fault(value, source))
                } else {
                    Ok(value)
                };
                match completion {
                    Ok(value) => {
                        self.call_value(capability.resolve, &[value], Value::Undefined, host)?;
                    }
                    Err(error) => {
                        self.reject_promise_exception(capability.reject, error, host)?;
                    }
                }
            }
        }
        Ok(())
    }

    /// Drain FIFO Promise/queueMicrotask jobs without resetting the host's job
    /// allowance. Ordinary callback errors and unhandled rejections are bounded
    /// diagnostics; resource/capability failures cancel pending work and return.
    fn report_diagnostic_rejections(&mut self, diagnostics: &mut Vec<String>) -> Result<(), Fault> {
        let slots = self.objects.len();
        let start = self.promises.first_diagnostic_rejection.unwrap_or(slots).min(slots);
        // Uninspected slots still cost one step each. Use the ordinary step at
        // every clock/interrupt boundary and at exact step exhaustion.
        let mut skipped = start;
        while skipped != 0 {
            if self.steps & 255 == 0 {
                self.step()?;
                skipped -= 1;
            }
            let run = skipped.min(self.steps & 255);
            self.steps -= run;
            skipped -= run;
        }
        for index in start..slots {
            self.step()?;
            let promise = self.objects.handle_at(index);
            let Some(data) = self.objects.get_mut(promise).and_then(|object| object.promise.as_mut()) else { continue };
            if let State::Rejected(value) = &data.state {
                if !data.handled && !data.reported {
                    data.reported = true;
                    if diagnostics.len() < MAX_DIAGNOSTICS {
                        diagnostics.push(format!(
                            "Unhandled Promise rejection: {}",
                            bounded_diagnostic(&value.to_text())
                        ));
                    }
                }
            }
        }
        self.promises.first_diagnostic_rejection = None;
        Ok(())
    }

    pub fn microtask_checkpoint(&mut self, host: &mut dyn Host) -> Result<Vec<String>, String> {
        self.flush_native_microtask_cancellations(host);
        if self.job_failed_fatally || self.promises.draining || self.call_depth != 0 || self.eval_depth != 0 {
            return Ok(Vec::new());
        }
        self.finish_choices(host)?;
        self.promises.draining = true;
        self.promises.interrupted = None;
        self.promises.allocation_trace = AllocationTrace::default();
        let mut diagnostics = Vec::new();
        let result = (|| {
            self.retire_inactive_transforms(host)?;
            self.retire_inactive_stream_pipes(host)?;
            self.retire_inactive_default_stream_tees(host)?;
            self.flush_transform_observer_cleanup()?;
            let mut executed = 0usize;
            while !self.promises.jobs.is_empty() {
                #[cfg(test)]
                if self.limits.test_entry_arenas && executed == self.limits.capacity.promise_jobs {
                    return Err(Fault::new(format!("Microtask checkpoint limit reached ({} jobs).", self.limits.capacity.promise_jobs)));
                }
                // Check work before taking ownership of a host ticket.
                check_interrupt(self.execution_interrupt.as_ref())?;
                self.step()?;
                executed = executed.checked_add(1).ok_or_else(|| Fault::new("Microtask execution counter overflow."))?;
                let (realm, job) = self.promises.jobs.pop_front().unwrap();
                let kind = job.allocation_kind();
                let observers = matches!(job, Job::MutationObservers);
                let first = self.function_arena.script_created;
                self.promises.allocation_trace.active = Some((kind, first));
                self.promises.allocation_trace.started[kind] += 1;
                self.promises.jobs_started[kind] = self.promises.jobs_started[kind].saturating_add(1);
                let result = self.run_promise_job(realm, job, host);
                self.flush_native_microtask_cancellations(host);
                self.promises.allocation_trace.active = None;
                self.promises.allocation_trace.scripts[kind] += self.function_arena.script_created.saturating_sub(first);
                if result.is_ok() {
                    self.promises.allocation_trace.succeeded[kind] += 1;
                    self.promises.jobs_succeeded[kind] = self.promises.jobs_succeeded[kind].saturating_add(1);
                }
                if let Err(error) = result {
                    if error.exception.is_none() {
                        if observers && self.interrupted() { self.requeue_mutation_observers(); }
                        return Err(error);
                    }
                    // A realm-less reaction can throw from its capability. End
                    // this job without attributing the exception to any global.
                    if matches!(realm, JobRealm::NoRealm) {
                        continue;
                    }
                    self.record_stage_fault("microtask", &error);
                    if diagnostics.len() < MAX_DIAGNOSTICS {
                        diagnostics.push(format!(
                            "Microtask callback error: {}",
                            bounded_diagnostic(&error.message)
                        ));
                    }
                }
            }
            self.flush_transform_observer_cleanup()?;
            self.publish_promise_rejections()?;
            self.report_diagnostic_rejections(&mut diagnostics)
        })();
        self.promises.draining = false;
        if let Err(error) = &result { self.record_stage_fault("microtask", error); }
        if result.is_err() {
            self.job_failed_fatally = true;
            self.cancel_microtasks();
            self.flush_native_microtask_cancellations(host);
        }
        self.collect_environments();
        result.map(|()| diagnostics).map_err(Fault::display)
    }

    fn release_empty_microtask_storage(&mut self) {
        if self.promises.jobs.is_empty() {
            self.value_bytes -= self.promises.jobs.capacity() * std::mem::size_of::<QueuedJob>();
            self.promises.jobs = VecDeque::new();
        }
    }

    pub(super) fn flush_native_microtask_cancellations(&mut self, host: &mut dyn Host) {
        if self.promises.cancelled_host_jobs == 0 { return; }
        self.promises.jobs.retain(|(_, job)| {
            if let Job::CancelledHost(ticket) = job {
                host.cancel_native_microtask(*ticket);
                false
            } else { true }
        });
        self.promises.cancelled_host_jobs = 0;
        self.release_empty_microtask_storage();
    }

    /// End a job that has failed. A navigation that may still fail, or Stop, can
    /// interrupt a page that goes on: it loses the callback that ran, and the
    /// next turn runs what is queued behind it.
    pub fn cancel_microtasks(&mut self) {
        if !self.interrupted() { return self.discard_microtasks(); }
        for (_, job) in &mut self.promises.jobs {
            if let Job::Host(ticket) = job {
                *job = Job::CancelledHost(*ticket);
                self.promises.cancelled_host_jobs += 1;
            }
        }
        if self.has_queued_microtasks() { self.promises.interrupted.get_or_insert_with(Instant::now); }
    }

    /// When an interruption has left microtasks for the next turn.
    pub(crate) fn interrupted_microtasks(&self) -> Option<Instant> { self.promises.interrupted }

    /// Cancel existing queued callbacks and pending observers. Promise states
    /// remain ordinary document-owned values, but removed reactions never resume.
    /// Native tickets and their deque backing remain charged until a host entry
    /// acknowledges cancellation; Page teardown also retires its native owner.
    pub(crate) fn discard_microtasks(&mut self) {
        self.promises.interrupted = None;
        self.promises.first_diagnostic_rejection = None;
        self.clear_pending_rejections();
        self.promises.jobs.retain_mut(|(_, job)| {
            match job {
                Job::Host(ticket) => {
                    *job = Job::CancelledHost(*ticket);
                    self.promises.cancelled_host_jobs += 1;
                    true
                }
                Job::CancelledHost(_) => true,
                _ => { self.value_bytes -= job.payload_bytes(); false }
            }
        });
        self.release_empty_microtask_storage();
        for object in self.objects.iter_mut() {
            if let Some(data) = &mut object.promise {
                self.value_bytes -= data.reaction_storage_bytes();
                data.reactions = Vec::new();
                data.reported = true;
                data.transform_observer_cleanup = TransformObserverCleanup::Unqueued;
            }
        }
        self.promises.transform_observer_cleanup = None;
        self.promises.reactions = 0;
        self.retire_stream_pipes();
        self.retire_default_stream_tees();
        self.retire_pending_stream_iterations();
        self.cancel_mutation_observers();
    }

    /// Read-only snapshot; handled rejections here are not reported as errors.
    pub(crate) fn promise_state_report(&self) -> String {
        let (mut pending, mut fulfilled, mut rejected, mut handled, mut reported, mut reactions) = (0usize,0usize,0usize,0usize,0usize,0usize);
        let mut samples = String::new();
        let (mut pending_samples, mut rejected_samples) = (0,0);
        for (id, object) in self.objects.iter().enumerate() {
            let Some(data) = &object.promise else { continue; };
            reactions += data.reactions.len();
            match &data.state {
                State::Pending => {
                    pending += 1;
                    if pending_samples < 4 {
                        pending_samples += 1;
                        samples.push_str(&format!("Promise snapshot object={id} pending; reactions={}.\n",data.reactions.len()));
                    }
                }
                State::Fulfilled(_) => fulfilled += 1,
                State::Rejected(reason) => {
                    rejected += 1;
                    handled += usize::from(data.handled);
                    reported += usize::from(data.reported);
                    if rejected_samples < 4 {
                        rejected_samples += 1;
                        let preview = if data.rejection_source == ClassicErrorVisibility::Muted {
                            "[muted]".into()
                        } else {
                            self.diagnostic_value(reason)
                        };
                        samples.push_str(&format!("Promise snapshot object={id} rejected; handled={}; reported={}; reason={preview}.\n",data.handled,data.reported));
                    }
                }
            }
        }
        let mut queued = [0usize;3];
        for (_, job) in &self.promises.jobs { if !matches!(job,Job::CancelledHost(_)) { queued[job.allocation_kind()] += 1; } }
        format!("Promise snapshot: pending={pending}; fulfilled={fulfilled}; rejected={rejected} (handled={handled}, reported={reported}); pending reactions={reactions}; queued callback/reaction/thenable={queued:?}; lifetime jobs started={:?}, succeeded={:?}. Snapshot does not run jobs or change rejection reporting.\n{samples}",self.promises.jobs_started,self.promises.jobs_succeeded)
    }

    pub fn has_queued_microtasks(&self)->bool { self.promises.jobs.len() > self.promises.cancelled_host_jobs }
    #[cfg(test)]
    pub fn has_microtasks(&self) -> bool {
        self.has_queued_microtasks()
            || self.objects.iter().any(|object| {
                object.promise.as_ref().is_some_and(|data| {
                    matches!(data.state, State::Rejected(_)) && !data.handled && !data.reported
                })
            })
    }
}

fn bounded_diagnostic(text: &str) -> String {
    text.chars()
        .take(512)
        .flat_map(char::escape_default)
        .take(2048)
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn native_transform_stream_retired_observer_leaves_room_for_same_turn_settlement() {
        let mut runtime = Runtime::for_capacity_test();
        runtime.execute(r#"
            var seen = 0;
            var shared = new Promise(function() {});
            var pair = new TransformStream({start() { return shared; }});
            shared.then(function(value) { seen = value; });
        "#, &mut NoHost).unwrap();
        let Value::Object(shared) = runtime.binding_value(runtime.global_environment, "shared").unwrap()
        else { unreachable!() };
        let Value::Object(pair) = runtime.binding_value(runtime.global_environment, "pair").unwrap()
        else { unreachable!() };
        assert_eq!(runtime.objects[shared].promise.as_ref().unwrap().reactions.len(), 2);
        runtime.retire_transform_stream(pair);
        assert!(runtime.promises.jobs.is_empty());
        let limit = runtime.limits.capacity.promises;
        runtime.limits.capacity.promises = 1;
        runtime.promise_settle(shared, Value::Number(42.0), false).unwrap();
        assert_eq!(runtime.promises.jobs.len(), 1);
        runtime.limits.capacity.promises = limit;
        assert!(runtime.microtask_checkpoint(&mut NoHost).unwrap().is_empty());
        assert_eq!(runtime.execute("seen;", &mut NoHost).unwrap().to_number(), 42.0);
    }

    #[test]
    fn promise_checkpoint_keeps_rejection_order_and_empty_scan_step_boundaries() {
        let mut runtime = Runtime::new();
        for _ in 0..513 {
            runtime.new_object(None).unwrap();
        }
        let first = runtime.new_stream_reader_promise(false).unwrap();
        let second = runtime.new_stream_reader_promise(false).unwrap();
        runtime.promise_settle(second, Value::String("second".into()), true).unwrap();
        runtime.promise_settle(first, Value::String("first".into()), true).unwrap();
        let slots = runtime.objects.len();
        for expected in [
            &["Unhandled Promise rejection: first", "Unhandled Promise rejection: second"][..],
            &[][..],
        ] {
            runtime.begin_job();
            let before = runtime.steps;
            assert_eq!(runtime.microtask_checkpoint(&mut NoHost).unwrap(), expected);
            assert_eq!(before - runtime.steps, slots);
        }
        runtime.begin_job();
        runtime.steps = slots - 1;
        assert!(runtime.microtask_checkpoint(&mut NoHost).unwrap_err().contains("step limit"));
        assert_eq!(runtime.steps, 0);
        runtime.begin_job();
        runtime.steps = 512;
        runtime.job_deadline = Instant::now();
        assert!(runtime.microtask_checkpoint(&mut NoHost).unwrap_err().contains("time limit"));
        runtime.begin_job();
        assert!(runtime.microtask_checkpoint(&mut NoHost).unwrap().is_empty());
    }

    #[test]
    fn environment_root_index_handles_slot_reuse_and_scratch_exhaustion() {
        let mut runtime = Runtime::new();
        let (first, _) = runtime.new_unpublished_native_promise().unwrap();
        runtime.discard_unpublished_native_promise(&first);
        let (replacement, _) = runtime.new_unpublished_native_promise().unwrap();
        assert!(super::super::reuses_slot(replacement.object, first.object) && runtime.objects.get(first.object).is_none());
        let count = |runtime: &Runtime| {
            let mut visits = 0;
            runtime.visit_environment_root_objects(|object| {
                if object.promise.is_some() { visits += 1; }
            });
            visits
        };
        let expected = runtime.objects.iter().filter(|object| object.promise.is_some()).count();
        assert_eq!(count(&runtime), expected);
        let before = runtime.root_storage_bytes();
        let capacity = runtime.environment_root_objects.as_ref().unwrap().capacity();
        let mut next = replacement.object;
        while super::super::script_heap::slot(next) / (usize::BITS as usize) < capacity {
            next = runtime.new_object(None).unwrap();
        }
        let budget = runtime.limits.heap.retained_values;
        runtime.limits.heap.retained_values = 0;
        runtime.mark_environment_root_object(next);
        runtime.limits.heap.retained_values = budget;
        assert!(runtime.environment_root_objects.is_none());
        assert!(runtime.root_storage_bytes() < before);
        assert_eq!(count(&runtime), expected);
        runtime.collect_environments();
        assert!(runtime.native_promise_pending(&replacement).unwrap());
    }

    #[test]
    fn window_fetch_unpublished_promise_refunds_admission_and_terminal_refusal_settles() {
        let mut runtime = Runtime::new();
        let baseline = (runtime.objects.len(), runtime.value_bytes, runtime.promises.count);
        let (staged, _) = runtime.new_unpublished_native_promise().unwrap();
        runtime.discard_unpublished_native_promise(&staged);
        assert_eq!((runtime.objects.len(), runtime.value_bytes, runtime.promises.count), baseline);
        // No object currently occupies the discarded slot. A collection here
        // must be safe before the next promise reuses its identity.
        runtime.collect_environments();

        let (exported, _) = runtime.new_native_promise().unwrap();
        let object_limit = runtime.limits.heap.objects;
        runtime.limits.heap.objects = runtime.objects.len();
        assert!(runtime.settle_fetch_network_error(&exported).is_err());
        assert!(matches!(
            runtime.objects[exported.object].promise.as_ref().unwrap().state,
            State::Rejected(Value::Undefined)
        ));

        runtime.limits.heap.objects = object_limit;
        runtime.begin_job();
        let (next, _) = runtime.new_native_promise().unwrap();
        runtime.settle_fetch_network_error(&next).unwrap();
        assert!(matches!(
            runtime.objects[next.object].promise.as_ref().unwrap().state,
            State::Rejected(Value::Object(_))
        ));
    }

    use super::*;

    #[test]
    fn bounded_runtime_diagnostics_do_not_run_getters_or_mutate_promise_state() {
        let mut runtime=Runtime::for_test();
        runtime.execute(r#"
var getterHits=0,jobHits=0,error=Error('original');
Object.defineProperty(error,'message',{get:function(){getterHits++;throw 'getter ran';}});
var held=new Promise(function(){});held.then(function(){});
Promise.reject(error).catch(function(){return 7;});
Promise.resolve(4).then(function(){return 5;});queueMicrotask(function(){jobHits++;});
"#,&mut NoHost).unwrap();
        let before=(runtime.job_usage(),runtime.objects.len(),runtime.functions.len(),runtime.value_bytes,runtime.promises.jobs.len());
        let first=runtime.promise_state_report();
        assert_eq!(first,runtime.promise_state_report());
        assert!(first.contains("pending=4; fulfilled=1; rejected=1"),"{first}");
        assert!(first.contains("queued callback/reaction/thenable=[1, 2, 0]"),"{first}");
        assert!(first.contains("handled=true; reported=false; reason=Error."),"{first}");
        assert_eq!(before,(runtime.job_usage(),runtime.objects.len(),runtime.functions.len(),runtime.value_bytes,runtime.promises.jobs.len()));
        assert!(runtime.microtask_checkpoint(&mut NoHost).unwrap().is_empty());
        let after=runtime.promise_state_report();
        assert!(after.contains("pending=2; fulfilled=3; rejected=1"),"{after}");
        assert!(after.contains("lifetime jobs started=[1, 2, 0], succeeded=[1, 2, 0]"),"{after}");
        assert_eq!(runtime.execute("getterHits===0&&jobHits===1;",&mut NoHost).unwrap().to_text(),"true");
    }

    #[test]
    fn bounded_runtime_diagnostics_show_native_errors_without_conversion_and_cap_samples() {
        let mut runtime=Runtime::for_test();
        let error=runtime.execute("var hits=0,e=Error('marker\\nline');e.toString=function(){hits++;throw 'conversion';};throw e;",&mut NoHost).unwrap_err();
        assert!(error.contains("Uncaught exception: Error: marker\\nline"),"{error}");
        runtime.begin_job();
        runtime.execute("for(var i=0;i<10;i++){try{throw Error('handled '+i);}catch(e){}}",&mut NoHost).unwrap();
        let caught=runtime.caught_error_report();
        assert_eq!(caught.matches("Caught native Error sample").count(),8);
        assert!(caught.contains("omitted: 2"),"{caught}");
        assert_eq!(caught,runtime.caught_error_report());
        runtime.execute("Object.defineProperty(e,'message',{value:{toString:function(){hits++;throw 'conversion';}}});",&mut NoHost).unwrap();
        let error=runtime.execute("throw e;",&mut NoHost).unwrap_err();
        assert!(error.ends_with("throw e;"),"{error}");
        assert!(error.contains("Uncaught exception: Error"),"{error}");
        assert_eq!(runtime.execute("hits;",&mut NoHost).unwrap().to_number(),0.0);
        let huge=runtime.error_object("Error",Some("\u{10ffff}".repeat(20000))).unwrap();
        assert!(runtime.diagnostic_value(&huge).len()<=2055);
    }

    #[test]
    fn reused_promise_closure_slot_dispatches_its_new_value_and_drops_old_candidate_tag() {
        let mut runtime = Runtime::for_capacity_test();
        runtime.execute("var holder={};holder.fn=function gone(){};holder.fn=null;0;", &mut NoHost).unwrap();
        let id = *runtime.object_assigned_closures.iter().next().unwrap();
        runtime.retire_proven_inactive_candidate(id).unwrap();
        let before = (runtime.functions.len(), runtime.function_arena.script_created);
        let closure = runtime.promise_function(Closure::FinallyValue { value: Value::Number(17.0), rejection: None }).unwrap();
        assert!(matches!(closure, Value::Function(found) if super::super::reuses_slot(found, id) && !runtime.object_assigned_closures.contains(&found)));
        assert!(!runtime.object_assigned_closures.contains(&id));
        assert_eq!((runtime.functions.len(), runtime.function_arena.script_created), before);
        assert_eq!(runtime.invoke(closure, &[], Value::Undefined, &mut NoHost).unwrap().to_number(), 17.0);
    }

    #[derive(Default)]
    struct TicketHost {
        next: u64,
        pending: std::collections::BTreeSet<u64>,
        cancelled: Vec<u64>,
        ran: Vec<u64>,
        fail_run: bool,
    }
    impl Host for TicketHost {
        fn get(&mut self,_:u32,_:&str)->Result<Value,String>{Err("No native reads.".into())}
        fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{Err("No native writes.".into())}
        fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{Err("No native calls.".into())}
        fn prepare_native_microtask(&mut self,_:u32,_:&str,_:&[Value],_:bool)->Result<Option<u64>,String>{
            self.next+=1;self.pending.insert(self.next);Ok(Some(self.next))
        }
        fn finish_native_microtask(&mut self,ticket:u64)->bool{self.pending.contains(&ticket)}
        fn cancel_native_microtask(&mut self,ticket:u64){
            if self.pending.remove(&ticket){self.cancelled.push(ticket);}
        }
        fn run_native_microtask(&mut self,ticket:u64)->Result<(),String>{
            if self.fail_run { return Err("Native job admission failed.".into()); }
            assert!(self.pending.remove(&ticket));self.ran.push(ticket);Ok(())
        }
    }
    fn queue_native_ticket(runtime:&mut Runtime,host:&mut TicketHost)->u64 {
        let ticket=runtime.prepare_host_microtask(host,1,"source",&[],true).unwrap().unwrap();
        runtime.finish_host_microtask(host,Some(ticket)).unwrap();
        ticket
    }

    #[test]
    fn native_microtask_work_failure_before_and_after_pop_cancels_each_ticket_and_recovers() {
        for (steps,fail_run) in [(0,false),(1,false),(1000,true)] {
            let mut runtime=Runtime::new();
            let mut host=TicketHost {fail_run,..TicketHost::default()};
            let before=runtime.value_bytes;
            let first=queue_native_ticket(&mut runtime,&mut host);
            let second=queue_native_ticket(&mut runtime,&mut host);
            runtime.steps=steps;
            let error=runtime.microtask_checkpoint(&mut host).unwrap_err();
            assert!(error.contains(if fail_run {"Native job admission failed"} else {"Execution step limit"}),"{error}");
            assert!(host.ran.is_empty());
            assert!(host.pending.is_empty());
            assert_eq!(host.cancelled,vec![first,second]);
            assert_eq!(runtime.value_bytes,before);
            assert_eq!(runtime.promises.jobs.capacity(),0);
            assert_eq!(runtime.promises.cancelled_host_jobs,0);
            runtime.begin_job();
            host.fail_run=false;
            let fresh=queue_native_ticket(&mut runtime,&mut host);
            assert!(runtime.microtask_checkpoint(&mut host).unwrap().is_empty());
            assert_eq!(host.ran,vec![fresh]);
        }
    }

    #[test]
    fn native_microtask_host_free_cancellation_keeps_paid_tickets_until_host_acknowledgement() {
        for native_settlement in [false,true] {
            let mut runtime=Runtime::new();
            let mut host=TicketHost::default();
            let (promise,_)=runtime.new_native_promise().unwrap();
            let before=runtime.value_bytes;
            let first=queue_native_ticket(&mut runtime,&mut host);
            let second=queue_native_ticket(&mut runtime,&mut host);
            let backing=runtime.promises.jobs.capacity()*std::mem::size_of::<QueuedJob>();
            if native_settlement {
                runtime.steps=0;
                assert!(runtime.settle_native_promise(&promise,NativePromiseOutcome::Fulfill).is_err());
            } else {
                runtime.limits.capacity.source_bytes=0;
                assert!(runtime.compile_handler("return 1;").is_err());
            }
            runtime.cancel_microtasks();
            assert_eq!(runtime.promises.cancelled_host_jobs,2);
            assert!(!runtime.has_queued_microtasks());
            assert_eq!(runtime.value_bytes,before+backing);
            assert_eq!(host.pending.len(),2);
            // A fatal job still acknowledges cancellation before returning.
            assert!(runtime.microtask_checkpoint(&mut host).unwrap().is_empty());
            assert_eq!(host.cancelled,vec![first,second]);
            assert!(host.ran.is_empty());
            assert!(host.pending.is_empty());
            assert_eq!(runtime.value_bytes,before);
            assert_eq!(runtime.promises.jobs.capacity(),0);
        }
    }

    #[test]
    fn native_microtask_enqueue_refusal_retires_the_prepared_ticket() {
        let mut runtime=Runtime::new();
        let mut host=TicketHost::default();
        let before=runtime.value_bytes;
        runtime.limits.heap.retained_values=before;
        assert!(runtime.prepare_host_microtask(&mut host,1,"source",&[],true).is_err());
        assert!(host.pending.is_empty());
        assert_eq!(host.cancelled,vec![1]);
        assert_eq!(runtime.value_bytes,before);
        assert_eq!(runtime.promises.jobs.capacity(),0);
    }

    #[test]
    fn browser_microtask_fifo_exceeds_former_queue_count_and_checkpoint_count() {
        let mut runtime = Runtime::new();
        runtime.execute("var hits=0,ordered=true;function first(){ordered=ordered&&hits===0;hits++;}function middle(){hits++;}function last(){ordered=ordered&&hits===69999;hits++;}queueMicrotask(first);for(var i=1;i<69999;i++)queueMicrotask(middle);queueMicrotask(last);", &mut NoHost).unwrap();
        assert_eq!(runtime.promises.jobs.len(),70000);
        let capacity=runtime.promises.jobs.capacity();
        assert!(runtime.microtask_checkpoint(&mut NoHost).unwrap().is_empty());
        assert_eq!(runtime.promises.jobs.capacity(),capacity);
        assert_eq!(runtime.execute("ordered&&hits===70000;", &mut NoHost).unwrap().to_text(),"true");
        runtime.begin_job();
        runtime.execute("hits=0;function again(){if(++hits<270000)queueMicrotask(again);}queueMicrotask(again);", &mut NoHost).unwrap();
        assert!(runtime.microtask_checkpoint(&mut NoHost).unwrap().is_empty());
        assert_eq!(runtime.binding_value(0,"hits").unwrap().to_number(),270000.0);
    }

    #[test]
    fn microtask_storage_refusal_is_atomic_and_cancel_refunds_actual_deque_capacity() {
        let mut runtime=Runtime::new();
        let callback=runtime.execute("var hits=0;function queued(){hits++;}queued;",&mut NoHost).unwrap();
        let Value::Function(callback)=callback else {panic!("callback")};
        let before=runtime.value_bytes;
        let limit=runtime.limits.heap.retained_values;
        let slot=std::mem::size_of::<QueuedJob>();
        runtime.limits.heap.retained_values=before+slot-1;
        assert!(runtime.promise_enqueue(Job::Callback(callback)).is_err());
        assert_eq!((runtime.value_bytes,runtime.promises.jobs.len(),runtime.promises.jobs.capacity()),(before,0,0));
        runtime.limits.heap.retained_values=before+slot;
        runtime.promise_enqueue(Job::Callback(callback)).unwrap();
        assert_eq!((runtime.value_bytes,runtime.promises.jobs.capacity()),(before+slot,1));
        let work=runtime.copy_bytes;
        assert!(runtime.promise_enqueue(Job::Callback(callback)).is_err());
        assert_eq!(runtime.copy_bytes,work);
        assert_eq!(runtime.promises.jobs.len(),1);
        runtime.cancel_microtasks();
        assert_eq!((runtime.value_bytes,runtime.promises.jobs.capacity()),(before,0));
        runtime.limits.heap.retained_values=limit;
        runtime.begin_job();
        runtime.promise_enqueue(Job::Callback(callback)).unwrap();
        assert!(runtime.microtask_checkpoint(&mut NoHost).unwrap().is_empty());
        assert_eq!(runtime.binding_value(0,"hits").unwrap().to_number(),1.0);
        let before=runtime.value_bytes;
        let backing=runtime.promises.jobs.capacity()*slot;
        runtime.cancel_microtasks();
        assert_eq!(runtime.value_bytes,before-backing);
    }

    #[test]
    fn active_reaction_payload_stays_admitted_while_the_author_handler_allocates() {
        let mut runtime=Runtime::new();
        runtime.define_global("candidate",Value::String("n".repeat(12000))).unwrap();
        runtime.execute("var held=null;function observer(value){held=candidate;}observer(null);held=null;",&mut NoHost).unwrap();
        let Value::Function(handler)=runtime.binding_value(0,"observer").unwrap() else {panic!("handler")};
        let capability=runtime.new_promise_capability(Value::Function(runtime.promises.constructor.unwrap()),&mut NoHost).unwrap();
        runtime.promise_enqueue(Job::Reaction{capability,handler:Some(handler),value:Value::String("p".repeat(16000)),rejection:None}).unwrap();
        let payload=runtime.promises.jobs.front().unwrap().1.payload_bytes();
        let backing=runtime.promises.jobs.capacity()*std::mem::size_of::<QueuedJob>();
        let before=runtime.value_bytes;
        let limit=runtime.limits.heap.retained_values;
        runtime.limits.heap.retained_values=before+8000;
        let error=runtime.microtask_checkpoint(&mut NoHost).unwrap_err();
        assert!(error.contains("Retained value"),"{error}");
        assert!(matches!(runtime.binding_value(0,"held").unwrap(),Value::Null));
        assert_eq!(runtime.value_bytes,before-payload-backing);
        assert_eq!(runtime.promises.jobs.capacity(),0);
        runtime.limits.heap.retained_values=limit;
        runtime.begin_job();
        runtime.execute("queueMicrotask(observer);",&mut NoHost).unwrap();
        assert!(runtime.microtask_checkpoint(&mut NoHost).unwrap().is_empty());
        assert_eq!(runtime.binding_value(0,"held").unwrap().to_text().len(),12000);
    }

    #[test]
    fn browser_promise_identities_exceed_former_count_and_deliver_the_last_value() {
        let mut runtime=Runtime::new();
        runtime.execute("var last,answer=-1;for(var index=0;index<70000;index++)last=Promise.resolve(index);last.then(function(value){answer=value;});",&mut NoHost).unwrap();
        assert!(runtime.promises.count>65536);
        assert!(runtime.microtask_checkpoint(&mut NoHost).unwrap().is_empty());
        assert_eq!(runtime.binding_value(0,"answer").unwrap().to_number(),69999.0);
    }

    #[test]
    fn browser_pending_reactions_exceed_former_count_cancel_and_recover_with_real_callbacks() {
        let mut runtime=Runtime::new();
        runtime.execute("var gate,hits=0;var parent=new Promise(function(resolve){gate=resolve;});function observed(){hits++;}for(var index=0;index<70000;index++)parent.then(observed);",&mut NoHost).unwrap();
        let Value::Object(parent)=runtime.binding_value(0,"parent").unwrap() else {panic!("real pending Promise")};
        let data=runtime.objects[parent].promise.as_ref().unwrap();
        assert_eq!(data.reactions.len(),70000);
        let released=data.reaction_storage_bytes();
        let before=runtime.value_bytes;
        assert_eq!(runtime.promises.reactions,70000);
        assert!(!runtime.has_microtasks());
        runtime.cancel_microtasks();
        assert_eq!(runtime.value_bytes,before-released);
        assert_eq!(runtime.promises.reactions,0);
        assert_eq!(runtime.objects[parent].promise.as_ref().unwrap().reactions.capacity(),0);
        assert!(matches!(runtime.objects[parent].promise.as_ref().unwrap().state,State::Pending));
        runtime.begin_job();
        runtime.execute("if(hits!==0)throw 'cancelled observer ran';gate(23);parent.then(observed);",&mut NoHost).unwrap();
        assert!(runtime.microtask_checkpoint(&mut NoHost).unwrap().is_empty());
        assert_eq!(runtime.binding_value(0,"hits").unwrap().to_number(),1.0);
    }

    #[test]
    fn native_promise_storage_refusal_and_object_refusal_publish_no_identity_or_export() {
        let mut runtime=Runtime::new();
        let before=(runtime.value_bytes,runtime.objects.len(),runtime.promises.count,runtime.exported_object_roots.len());
        let limit=runtime.limits.heap.retained_values;
        runtime.limits.heap.retained_values=runtime.value_bytes+std::mem::size_of::<Data>()-1;
        assert!(runtime.new_native_promise().is_err());
        assert_eq!((runtime.value_bytes,runtime.objects.len(),runtime.promises.count,runtime.exported_object_roots.len()),before);
        runtime.limits.heap.retained_values=limit;
        let objects=runtime.limits.heap.objects;
        runtime.limits.heap.objects=runtime.objects.len();
        let copy=runtime.copy_bytes;
        assert!(runtime.new_native_promise().is_err());
        assert_eq!((runtime.value_bytes,runtime.objects.len(),runtime.promises.count,runtime.exported_object_roots.len()),before);
        assert!(runtime.copy_bytes<copy);
        runtime.limits.heap.objects=objects;
        let (token,_)=runtime.new_native_promise().unwrap();
        assert!(runtime.native_promise_pending(&token).unwrap());
        assert!(runtime.settle_native_promise(&token,NativePromiseOutcome::Fulfill).unwrap());
        assert!(!runtime.native_promise_pending(&token).unwrap());
    }

    #[test]
    fn stream_async_iterator_admission_refusal_refunds_unpublished_promises() {
        use crate::javascript::fetch_body_stream::Op;
        let mut runtime = Runtime::for_capacity_test();
        runtime.execute(r#"
            var stream = new Response('x').body, iterator = stream.values();
            var last, read = false;
            iterator.next().then(function(step) { read = !step.done && step.value[0] === 120; });
        "#, &mut NoHost).unwrap();
        let iterator = runtime.binding_value(runtime.global_environment, "iterator").unwrap();
        let state = |runtime: &Runtime| (
            runtime.objects.len(), runtime.value_bytes, runtime.promises.count, runtime.promises.reactions,
        );
        let before = state(&runtime);
        let object_limit = runtime.limits.heap.objects;
        // Admit the operation Promise but refuse the outward return Promise.
        runtime.limits.heap.objects = runtime.objects.len() + 1;
        let failure = runtime.fetch_body_stream_builtin(
            Op::IteratorReturn, &[Value::Number(17.0)], iterator.clone(), &mut NoHost,
        );
        assert!(failure.is_err());
        assert_eq!(state(&runtime), before);
        runtime.limits.heap.objects = object_limit;
        let promise_limit = runtime.limits.capacity.promises;
        let unrelated = runtime.new_promise().unwrap();
        let sink = runtime.new_promise().unwrap();
        let limit = runtime.promises.count + 2;
        while runtime.promises.reactions < limit - 1 {
            runtime.observe_stream_iteration(unrelated, sink, StreamIterationReaction::Forward).unwrap();
        }
        let before = state(&runtime);
        // Admit both identities and their local reaction but refuse admission
        // to the earlier operation. The earlier operation must survive.
        runtime.limits.capacity.promises = limit;
        let failure = runtime.fetch_body_stream_builtin(
            Op::IteratorReturn, &[Value::Number(17.0)], iterator, &mut NoHost,
        ).unwrap_err();
        assert!(failure.message.contains("Promise reaction limit"), "{}", failure.message);
        assert_eq!(state(&runtime), before);
        runtime.limits.capacity.promises = promise_limit;
        runtime.execute(r#"
            iterator.return(17).then(function(step) { last = step; });
            if (!stream.locked) throw 'queued return released before the read';
        "#, &mut NoHost).unwrap();
        assert!(runtime.microtask_checkpoint(&mut NoHost).unwrap().is_empty());
        runtime.execute(r#"
            if (!read || !last.done || last.value !== 17 || stream.locked) throw 'retry lost an operation';
        "#, &mut NoHost).unwrap();
    }

    #[test]
    fn reaction_storage_refusal_preserves_pending_state_and_identity_forwarding_recovers() {
        let mut runtime=Runtime::new();
        let parent=runtime.new_promise().unwrap();
        let capability=runtime.new_promise_capability(Value::Function(runtime.promises.constructor.unwrap()),&mut NoHost).unwrap();
        let Value::Object(child)=capability.promise else {panic!("real result Promise")};
        let before=runtime.value_bytes;
        let limit=runtime.limits.heap.retained_values;
        runtime.limits.heap.retained_values=before;
        assert!(runtime.observe_promise(parent,Reaction::Then {capability:capability.clone(),fulfill:None,reject:None,transform:None}).is_err());
        let data=runtime.objects[parent].promise.as_ref().unwrap();
        assert_eq!((data.reactions.len(),data.reactions.capacity()),(0,0));
        assert!(!data.handled);
        assert_eq!(runtime.value_bytes,before);
        assert_eq!(runtime.promises.reactions,0);
        runtime.limits.heap.retained_values=limit;
        runtime.observe_promise(parent,Reaction::Then {capability,fulfill:None,reject:None,transform:None}).unwrap();
        assert!(runtime.value_bytes>before);
        runtime.promise_settle(parent,Value::Number(17.0),false).unwrap();
        assert!(runtime.microtask_checkpoint(&mut NoHost).unwrap().is_empty());
        assert_eq!(runtime.promises.reactions,0);
        assert_eq!(runtime.objects[parent].promise.as_ref().unwrap().reactions.capacity(),0);
        assert!(matches!(&runtime.objects[child].promise.as_ref().unwrap().state,State::Fulfilled(Value::Number(value)) if *value==17.0));
    }

    #[test]
    fn partial_await_reaction_transfer_failure_refunds_every_abandoned_frame_and_backing() {
        let mut runtime=Runtime::for_test();
        runtime.execute("var gate,hits=0;var parent=new Promise(function(resolve){gate=resolve;});async function wait(){await parent;hits++;}wait();wait();wait();",&mut NoHost).unwrap();
        let Value::Object(parent)=runtime.binding_value(0,"parent").unwrap() else {panic!("real pending Promise")};
        let data=runtime.objects[parent].promise.as_ref().unwrap();
        assert_eq!(data.reactions.len(),3);
        let released=data.reaction_storage_bytes();
        assert!(released>data.reactions.capacity()*std::mem::size_of::<Reaction>());
        let before=runtime.value_bytes-runtime.retained_arena_bytes();
        let limit=runtime.limits.capacity.promises;
        runtime.limits.capacity.promises=1;
        let error=runtime.execute("gate(1);",&mut NoHost).unwrap_err();
        assert!(error.contains("Microtask queue limit"),"{error}");
        assert!(!runtime.has_microtasks());
        assert_eq!(runtime.promises.reactions,0);
        assert_eq!(runtime.objects[parent].promise.as_ref().unwrap().reactions.capacity(),0);
        assert_eq!(runtime.value_bytes-runtime.retained_arena_bytes(),before-released);
        runtime.limits.capacity.promises=limit;
        runtime.begin_job();
        runtime.execute("if(hits!==0)throw 'abandoned await ran';wait();",&mut NoHost).unwrap();
        assert!(runtime.microtask_checkpoint(&mut NoHost).unwrap().is_empty());
        assert_eq!(runtime.binding_value(0,"hits").unwrap().to_number(),1.0);
    }

    #[test]
    fn browser_thenable_resolution_exceeds_former_resolving_pair_count() {
        let mut runtime = Runtime::new();
        runtime.execute("var hits=0,answer=0;var item={then:function(resolve){if(++hits<70000)resolve(item);else resolve(17);}};Promise.resolve(item).then(function(value){answer=value;});", &mut NoHost).unwrap();
        assert!(runtime.microtask_checkpoint(&mut NoHost).unwrap().is_empty());
        assert!(runtime.promises.pairs.len()>65536);
        assert_eq!(runtime.execute("if(hits!==70000||answer!==17)throw 'thenable completion';'ok';",&mut NoHost).unwrap().to_text(),"ok");
    }

    #[test]
    fn browser_custom_capabilities_and_combinator_groups_exceed_former_counts() {
        let mut runtime = Runtime::new();
        let result=runtime.execute("var created=0,resolved=0;function finish(){resolved++;}function Custom(executor){created++;executor(finish,finish);}Custom.resolve=finish;for(var index=0;index<70000;index++){var result=Promise.all.call(Custom,[]);if(!(result instanceof Custom))throw 'custom promise object';}if(created!==70000||resolved!==70000)throw 'custom completions';'ok';",&mut NoHost).unwrap();
        assert_eq!(result.to_text(),"ok");
        assert_eq!(runtime.promises.capabilities.len(),70000);
        assert_eq!(runtime.promises.groups.len(),70000);
        assert!(!runtime.has_microtasks());
    }

    #[test]
    fn browser_custom_combinator_elements_exceed_former_count_and_keep_exact_order() {
        let mut runtime = Runtime::new();
        let result=runtime.execute("function Custom(executor){var self=this;executor(function(value){self.result=value;},function(reason){self.reason=reason;});}Custom.resolve=function(value){return {then:function(fulfill){fulfill(value);}};};var input=[];for(var index=0;index<70000;index++)input.push(index);var result=Promise.all.call(Custom,input);if(!(result instanceof Custom)||result.result.length!==70000||result.result[0]!==0||result.result[65536]!==65536||result.result[69999]!==69999)throw 'custom result order';'ok';",&mut NoHost).unwrap();
        assert_eq!(result.to_text(),"ok");
        assert_eq!(runtime.promises.elements.len(),70000);
        assert!(!runtime.has_microtasks());
    }

    #[test]
    fn combinator_metadata_refusal_emits_no_completion_and_recovers_after_restoring_storage() {
        let mut runtime=Runtime::new();
        let constructor=runtime.execute("var created=0,resolved=0,last;function finish(value){resolved++;last=value;}function Custom(executor){created++;executor(finish,finish);}Custom.resolve=function(value){return {then:function(fulfill){fulfill(value);}};};var empty=[],one=[1];Custom;",&mut NoHost).unwrap();
        let empty=runtime.binding_value(0,"empty").unwrap();
        let one=runtime.binding_value(0,"one").unwrap();
        for _ in 0..4 {runtime.promise_combinator(Op::All,constructor.clone(),&empty,&mut NoHost).unwrap();}
        assert_eq!(runtime.promises.groups.len(),runtime.promises.groups.capacity());
        runtime.new_promise_capability(constructor.clone(),&mut NoHost).unwrap();
        let before=(runtime.promises.groups.len(),runtime.promises.groups.capacity());
        let limit=runtime.limits.heap.retained_values;
        runtime.limits.heap.retained_values=runtime.value_bytes;
        let error=runtime.promise_combinator(Op::All,constructor.clone(),&empty,&mut NoHost).unwrap_err();
        assert!(error.exception.is_none()&&error.message.contains("Retained value"),"{}",error.message);
        assert_eq!((runtime.promises.groups.len(),runtime.promises.groups.capacity()),before);
        assert_eq!(runtime.binding_value(0,"resolved").unwrap().to_number(),4.0);
        runtime.limits.heap.retained_values=limit;
        runtime.begin_job();
        runtime.promise_combinator(Op::All,constructor.clone(),&empty,&mut NoHost).unwrap();
        assert_eq!(runtime.binding_value(0,"resolved").unwrap().to_number(),5.0);
        for _ in 0..4 {runtime.promise_combinator(Op::All,constructor.clone(),&one,&mut NoHost).unwrap();}
        assert_eq!(runtime.promises.elements.len(),runtime.promises.elements.capacity());
        runtime.prepare_environment_slot_storage().unwrap();
        assert!(runtime.functions.capacity()-runtime.functions.len()>=2);
        let before=(runtime.promises.elements.len(),runtime.promises.elements.capacity());
        runtime.limits.heap.retained_values=runtime.value_bytes+std::mem::size_of::<Element>()-1;
        let error=runtime.promise_combinator(Op::All,constructor.clone(),&one,&mut NoHost).unwrap_err();
        assert!(error.exception.is_none()&&error.message.contains("Retained value"),"{}",error.message);
        assert_eq!((runtime.promises.elements.len(),runtime.promises.elements.capacity()),before);
        assert_eq!(runtime.binding_value(0,"resolved").unwrap().to_number(),9.0);
        runtime.limits.heap.retained_values=limit;
        runtime.begin_job();
        runtime.promise_combinator(Op::All,constructor,&one,&mut NoHost).unwrap();
        assert_eq!(runtime.binding_value(0,"resolved").unwrap().to_number(),10.0);
        let Value::Object(values)=runtime.binding_value(0,"last").unwrap() else {panic!("real result array")};
        assert_eq!(runtime.get_property(values,"0").unwrap().to_number(),1.0);
    }

    #[test]
    fn promise_metadata_refusal_preserves_ids_and_recovers_for_real_callbacks() {
        let mut runtime = Runtime::new();
        let promise=runtime.new_promise().unwrap();
        let before=(runtime.value_bytes,runtime.objects.len(),runtime.functions.len());
        let limit=runtime.limits.heap.retained_values;
        runtime.limits.heap.retained_values=runtime.value_bytes;
        assert!(runtime.resolving_pair(promise, None).is_err());
        assert_eq!((runtime.value_bytes,runtime.objects.len(),runtime.functions.len()),before);
        assert!(runtime.promises.pairs.is_empty());
        assert_eq!(runtime.promises.pairs.capacity(),0);
        runtime.limits.heap.retained_values=limit;
        let (resolve,reject)=runtime.resolving_pair(promise, None).unwrap();
        runtime.call_value(resolve,&[Value::Number(17.0)],Value::Undefined,&mut NoHost).unwrap();
        runtime.call_value(reject,&[Value::Number(99.0)],Value::Undefined,&mut NoHost).unwrap();
        assert!(matches!(&runtime.objects[promise].promise.as_ref().unwrap().state,State::Fulfilled(Value::Number(value)) if *value==17.0));
        let constructor=runtime.execute("var received=0;function finish(value){received=value;}function Custom(executor){executor(finish,finish);}Custom;",&mut NoHost).unwrap();
        let before=(runtime.value_bytes,runtime.objects.len(),runtime.functions.len());
        runtime.limits.heap.retained_values=runtime.value_bytes;
        assert!(runtime.new_promise_capability(constructor.clone(),&mut NoHost).is_err());
        assert_eq!((runtime.value_bytes,runtime.objects.len(),runtime.functions.len()),before);
        assert!(runtime.promises.capabilities.is_empty());
        assert_eq!(runtime.promises.capabilities.capacity(),0);
        runtime.limits.heap.retained_values=limit;
        let capability=runtime.new_promise_capability(constructor,&mut NoHost).unwrap();
        runtime.call_value(capability.resolve,&[Value::Number(23.0)],Value::Undefined,&mut NoHost).unwrap();
        assert_eq!(runtime.binding_value(0,"received").unwrap().to_number(),23.0);
    }

    #[test]
    fn first_promise_closure_backing_failure_refunds_capture_for_append_and_reuse() {
        for reused in [false, true] {
            let mut runtime = Runtime::for_capacity_test();
            if reused {
                runtime.execute("var holder={};holder.fn=function gone(){};holder.fn=null;0;", &mut NoHost).unwrap();
                let id = *runtime.object_assigned_closures.iter().next().unwrap();
                runtime.retire_proven_inactive_candidate(id).unwrap();
            }
            runtime.fill_object_slots(0);
            let before = (runtime.functions.len(), runtime.function_arena.occupied, runtime.value_bytes, runtime.function_arena.script_created);
            let closure = Closure::FinallyValue { value: Value::String("retained".into()), rejection: None };
            assert!(runtime.promise_function(closure).is_err());
            assert_eq!((runtime.functions.len(), runtime.function_arena.occupied, runtime.function_arena.script_created), (before.0, before.1, before.3));
            assert_eq!(runtime.value_bytes, before.2);
            assert_eq!(runtime.functions.len(), runtime.function_properties.len());
            assert_eq!(runtime.functions.len(), runtime.function_realms.len());
            assert_eq!(runtime.functions.len(), runtime.function_initial_names.len());
        }
    }

    #[test]
    fn reachability_report_rejects_popped_or_draining_jobs_before_traversal() {
        let mut runtime = Runtime::for_capacity_test();
        runtime.promises.draining = true;
        assert!(runtime.persistent_allocation_report().contains("unavailable"));
        runtime.promises.draining = false;
        runtime.promises.allocation_trace.active = Some((0, 0));
        assert!(runtime.persistent_allocation_report().contains("unavailable"));
        runtime.promises.allocation_trace.active = None;
        assert!(runtime.persistent_allocation_report().contains("No collection or slot reuse"));
    }

    #[test]
    fn microtask_allocation_trace_distinguishes_jobs_and_resets_without_changing_work() {
        let mut runtime = Runtime::for_capacity_test();
        runtime.execute("var a,b,c;queueMicrotask(function(){a=function(){};});Promise.resolve(1).then(function(){b=function(){};});Promise.resolve({then:function(resolve){c=function(){};resolve(1);}});", &mut NoHost).unwrap();
        runtime.microtask_checkpoint(&mut NoHost).unwrap();
        let trace = &runtime.promises.allocation_trace;
        assert_eq!(trace.active, None);
        assert_eq!(trace.started, [1, 1, 1]);
        assert_eq!(trace.succeeded, [1, 1, 1]);
        assert_eq!(trace.scripts, [1, 1, 1]);
        let before = (runtime.functions.len(), runtime.objects.len(), runtime.job_usage());
        let report = runtime.microtask_allocation_diagnostic();
        assert!(report.contains("script-created=[1, 1, 1]") && report.contains("resolving-pairs="), "{report}");
        assert_eq!((runtime.functions.len(), runtime.objects.len(), runtime.job_usage()), before);
        runtime.microtask_checkpoint(&mut NoHost).unwrap();
        assert_eq!(runtime.promises.allocation_trace.started, [0; 3]);
        assert_eq!(runtime.promises.allocation_trace.scripts, [0; 3]);
    }

    #[test]
    fn microtask_allocation_trace_identifies_active_fatal_job_and_restores_context() {
        for (kind, name, source) in [
            (0, "callback", "queueMicrotask(function(){for(var i=0;i<1100;i++)(function(){})();});"),
            (1, "reaction", "Promise.resolve(1).then(function(){for(var i=0;i<1100;i++)(function(){})();});"),
            (2, "thenable", "Promise.resolve({then:function(){for(var i=0;i<1100;i++)(function(){})();}});"),
        ] {
            let mut runtime = Runtime::for_capacity_test();
            runtime.execute(source, &mut NoHost).unwrap();
            let error = runtime.microtask_checkpoint(&mut NoHost).unwrap_err();
            assert!(error.contains("Function limit reached (1024)") && error.contains(&format!("microtasks-active=Some(\"{name}\")")), "{error}");
            let trace = &runtime.promises.allocation_trace;
            assert_eq!(trace.active, None);
            assert_eq!(trace.started.iter().sum::<usize>(), 1);
            assert_eq!(trace.started[kind], 1);
            assert_eq!(trace.succeeded, [0; 3]);
            assert!(trace.scripts[kind] > 0);
            assert!(runtime.promises.jobs.is_empty());
            assert!(!runtime.promises.draining);
            assert_eq!((runtime.active_realm, runtime.call_depth, runtime.eval_depth), (None, 0, 0));
        }
    }

    struct NoHost;
    impl Host for NoHost {
        fn get(&mut self, _: u32, _: &str) -> Result<Value, String> {
            Err("No native property reads.".into())
        }
        fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> {
            Err("No native property writes.".into())
        }
        fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> {
            Err("No native calls.".into())
        }
    }

    fn completed(source: &str, check: &str) {
        let mut runtime = Runtime::for_test();
        runtime.execute(source, &mut NoHost).unwrap();
        assert!(runtime
            .microtask_checkpoint(&mut NoHost)
            .unwrap()
            .is_empty());
        assert_eq!(
            runtime.execute(check, &mut NoHost).unwrap().to_text(),
            "true"
        );
        assert_eq!(runtime.call_depth, 0);
        assert_eq!(runtime.eval_depth, 0);
    }

    #[test]
    fn native_promise_real_identity_fifo_and_exactly_once_settlement() {
        let mut runtime = Runtime::for_test();
        let (token, value) = runtime.new_native_promise().unwrap();
        assert!(runtime.native_promise_pending(&token).unwrap());
        assert!(runtime.exported_object_roots.contains(&token.object));
        runtime.define_global("nativePlay", value).unwrap();
        runtime.execute(r#"
var log='';
if(!(nativePlay instanceof Promise)||Object.prototype.toString.call(nativePlay)!=='[object Promise]')throw 'identity';
nativePlay.then(function(value){if(value!==undefined)throw 'value';log+='first;';queueMicrotask(function(){log+='nested;';});});
nativePlay.then(function(){log+='second;';});
queueMicrotask(function(){log+='queued;';});
"#, &mut NoHost).unwrap();
        assert!(runtime.settle_native_promise(&token, NativePromiseOutcome::Fulfill).unwrap());
        assert!(!runtime.native_promise_pending(&token).unwrap());
        let queued = runtime.promises.jobs.len();
        assert!(!runtime.settle_native_promise(&token, NativePromiseOutcome::RejectDom {
            name: "AbortError", message: "too late".into(),
        }).unwrap());
        assert_eq!(runtime.promises.jobs.len(), queued);
        assert_eq!(runtime.execute("log;", &mut NoHost).unwrap().to_text(), "");
        assert!(runtime.microtask_checkpoint(&mut NoHost).unwrap().is_empty());
        assert_eq!(runtime.execute("log;", &mut NoHost).unwrap().to_text(), "queued;first;second;nested;");
        assert!(!runtime.has_microtasks());
    }

    #[test]
    fn native_promise_refuses_other_runtime_and_invalid_identity_without_mutation() {
        let mut owner = Runtime::for_test();
        let mut other = Runtime::for_test();
        let (token, _) = owner.new_native_promise().unwrap();
        let before = (other.objects.len(), other.value_bytes, other.job_usage(), other.promises.jobs.len());
        assert!(other.native_promise_pending(&token).unwrap_err().contains("another Runtime"));
        assert!(other.settle_native_promise(&token, NativePromiseOutcome::Fulfill)
            .unwrap_err().contains("another Runtime"));
        assert_eq!((other.objects.len(), other.value_bytes, other.job_usage(), other.promises.jobs.len()), before);
        assert!(!other.invocation_failed_fatally());
        assert!(owner.native_promise_pending(&token).unwrap());
        let invalid = NativePromise { object: usize::MAX, ..token.clone() };
        assert!(owner.native_promise_pending(&invalid).unwrap_err().contains("Invalid"));
        let ordinary = owner.new_object(None).unwrap();
        let invalid = NativePromise { object: ordinary, ..token.clone() };
        assert!(owner.settle_native_promise(&invalid, NativePromiseOutcome::Fulfill).unwrap_err().contains("Invalid"));
        assert!(owner.settle_native_promise(&token, NativePromiseOutcome::Fulfill).unwrap());
        assert!(!owner.settle_native_promise(&token.clone(), NativePromiseOutcome::Fulfill).unwrap());
    }

    #[test]
    fn native_promise_keeps_creation_realm_intrinsics_after_global_replacement() {
        let mut runtime = Runtime::for_capacity_test();
        let main_prototype = runtime.promises.prototype.unwrap();
        let realm = runtime.allocate_intrinsic_realm().unwrap();
        let (token, value, prototype, dom_constructor) = runtime.with_intrinsic_realm(Some(realm), |runtime| {
            let dom_constructor = runtime.execute("var OriginalPromise=Promise,OriginalDom=DOMException;Promise=17;DOMException=19;OriginalDom;", &mut NoHost)
                .map_err(Fault::new)?;
            let (token, value) = runtime.new_native_promise()?;
            Ok((token, value, runtime.promises.prototype.unwrap(), dom_constructor))
        }).unwrap();
        assert_eq!(runtime.active_realm, None);
        assert_ne!(prototype, main_prototype);
        assert_eq!(token.realm, Some(realm));
        assert!(Arc::ptr_eq(&token.owner, &runtime.promises.native_owner));
        assert!(matches!(runtime.objects[token.object].prototype, Some(Ordinary::Object(id)) if id==prototype));
        runtime.define_global("nativePlay", value).unwrap();
        runtime.define_global("ChildPromisePrototype", Value::Object(prototype)).unwrap();
        runtime.define_global("ChildDom", dom_constructor).unwrap();
        runtime.execute(r#"
var checked=false;
if(Object.getPrototypeOf(nativePlay)!==ChildPromisePrototype)throw 'creation realm';
nativePlay.catch(function(reason){checked=Object.getPrototypeOf(reason)===ChildDom.prototype&&reason instanceof ChildDom&&!(reason instanceof DOMException)&&reason.name==='AbortError'&&reason.message==='native pause'&&reason.code===20;});
"#, &mut NoHost).unwrap();
        assert!(runtime.settle_native_promise(&token, NativePromiseOutcome::RejectDom {
            name: "AbortError", message: "native pause".into(),
        }).unwrap());
        assert_eq!(runtime.active_realm, None);
        assert!(runtime.microtask_checkpoint(&mut NoHost).unwrap().is_empty());
        assert_eq!(runtime.execute("checked;", &mut NoHost).unwrap().to_text(), "true");
    }

    #[test]
    fn native_promise_operation_rejects_only_ordinary_exceptions() {
        let mut runtime = Runtime::for_test();
        let before = (runtime.promises.count, runtime.objects.len(), runtime.value_bytes);
        let fatal = match runtime.rejected_native_operation(Fault::new("native capability unavailable")) {
            Err(fault) => fault, Ok(_) => panic!("fatal became a Promise"),
        };
        assert!(fatal.exception.is_none());
        assert_eq!((runtime.promises.count, runtime.objects.len(), runtime.value_bytes), before);
        let value = runtime.rejected_native_operation(Fault::exception("TypeError", "wrong native receiver")).unwrap();
        runtime.define_global("failedPlay", value).unwrap();
        runtime.execute("var rejected=false;failedPlay.catch(function(error){rejected=error instanceof TypeError&&error.message==='wrong native receiver';});", &mut NoHost).unwrap();
        assert!(runtime.microtask_checkpoint(&mut NoHost).unwrap().is_empty());
        assert_eq!(runtime.execute("rejected;", &mut NoHost).unwrap().to_text(), "true");
    }

    #[test]
    fn native_promise_small_identity_limit_refuses_without_partial_export_and_recovers() {
        let mut runtime = Runtime::for_test();
        let normal = runtime.limits.capacity.promises;
        runtime.limits.capacity.promises = runtime.promises.count;
        let before = (runtime.objects.len(), runtime.value_bytes, runtime.exported_object_roots.len());
        let error = match runtime.new_native_promise() { Err(error) => error, Ok(_) => panic!("limit accepted") };
        assert!(error.exception.is_none() && error.message.contains("Promise identity limit"));
        assert_eq!((runtime.objects.len(), runtime.value_bytes, runtime.exported_object_roots.len()), before);
        runtime.limits.capacity.promises = normal;
        runtime.begin_job();
        let (token, _) = runtime.new_native_promise().unwrap();
        assert!(runtime.settle_native_promise(&token, NativePromiseOutcome::Fulfill).unwrap());
        runtime.steps = 0;
        assert!(!runtime.settle_native_promise(&token, NativePromiseOutcome::Fulfill).unwrap());
    }

    #[test]
    fn native_promise_settlement_work_failure_cancels_observers_and_recovers_in_new_job() {
        let mut runtime = Runtime::for_test();
        let (token, value) = runtime.new_native_promise().unwrap();
        runtime.define_global("nativePlay", value).unwrap();
        runtime.execute("var log='';nativePlay.then(function(){log+='old;';});queueMicrotask(function(){log+='stale;';});", &mut NoHost).unwrap();
        runtime.steps = 0;
        assert!(runtime.settle_native_promise(&token, NativePromiseOutcome::Fulfill).unwrap_err().contains("limit"));
        assert!(runtime.invocation_failed_fatally());
        assert!(runtime.native_promise_pending(&token).unwrap());
        assert!(!runtime.has_microtasks());
        runtime.begin_job();
        runtime.execute("nativePlay.then(function(){log+='fresh;';});", &mut NoHost).unwrap();
        assert!(runtime.settle_native_promise(&token, NativePromiseOutcome::Fulfill).unwrap());
        assert!(runtime.microtask_checkpoint(&mut NoHost).unwrap().is_empty());
        assert_eq!(runtime.execute("log;", &mut NoHost).unwrap().to_text(), "fresh;");
    }

    #[test]
    fn native_promise_reaction_queue_failure_preserves_settled_state_without_replay() {
        let mut runtime = Runtime::for_test();
        let (token, value) = runtime.new_native_promise().unwrap();
        runtime.define_global("nativePlay", value).unwrap();
        runtime.execute("var log='';nativePlay.then(function(){log+='old1;';});nativePlay.then(function(){log+='old2;';});", &mut NoHost).unwrap();
        let normal = runtime.limits.capacity.promises;
        runtime.limits.capacity.promises = 1;
        assert!(runtime.settle_native_promise(&token, NativePromiseOutcome::Fulfill)
            .unwrap_err().contains("Microtask queue limit"));
        assert!(runtime.invocation_failed_fatally());
        assert!(!runtime.native_promise_pending(&token).unwrap());
        assert!(!runtime.has_microtasks());
        runtime.limits.capacity.promises = normal;
        runtime.begin_job();
        assert!(!runtime.settle_native_promise(&token, NativePromiseOutcome::RejectDom {
            name: "AbortError", message: "must not replace fulfillment".into(),
        }).unwrap());
        runtime.execute("nativePlay.then(function(){log+='fresh;';});", &mut NoHost).unwrap();
        assert!(runtime.microtask_checkpoint(&mut NoHost).unwrap().is_empty());
        assert_eq!(runtime.execute("log;", &mut NoHost).unwrap().to_text(), "fresh;");
    }

    #[test]
    fn native_promise_prior_capability_fatal_refuses_settlement_without_carryover_jobs() {
        let mut runtime = Runtime::for_test();
        let (token, value) = runtime.new_native_promise().unwrap();
        runtime.define_global("nativePlay", value).unwrap();
        runtime.define_global("opaque", Value::Host(7)).unwrap();
        runtime.execute("var log='';nativePlay.then(function(){log+='old;';});", &mut NoHost).unwrap();
        assert!(runtime.execute("opaque.missing;", &mut NoHost).unwrap_err().contains("No native property reads"));
        assert!(runtime.steps > 0 && runtime.invocation_failed_fatally());
        let before = (runtime.objects.len(), runtime.value_bytes, runtime.job_usage());
        assert!(runtime.settle_native_promise(&token, NativePromiseOutcome::RejectDom {
            name: "AbortError", message: "must not materialize".into(),
        }).unwrap_err().contains("requires a new job"));
        assert_eq!((runtime.objects.len(), runtime.value_bytes, runtime.job_usage()), before);
        assert!(runtime.native_promise_pending(&token).unwrap());
        assert!(!runtime.has_microtasks());
        runtime.begin_job();
        runtime.execute("nativePlay.then(function(){log+='new;';});", &mut NoHost).unwrap();
        assert!(runtime.settle_native_promise(&token, NativePromiseOutcome::Fulfill).unwrap());
        assert!(runtime.microtask_checkpoint(&mut NoHost).unwrap().is_empty());
        assert_eq!(runtime.execute("log;", &mut NoHost).unwrap().to_text(), "new;");
    }

    #[test]
    fn promise_constructor_and_resolution_have_real_identity_and_deferred_reactions() {
        let mut runtime = Runtime::for_test();
        runtime.execute(r#"
var log='',saved;
var p=new Promise(function(resolve,reject){log+='executor;';saved=resolve;resolve(3);reject(8);throw 9;});
var q=p.then(function(value){log+=value+';';return value+1;});
q.then(function(value){log+=value+';';});
if(log!=='executor;'||p===q||Promise.resolve(p)!==p||!(p instanceof Promise))throw 'identity';
if(typeof p.then!=='function'||Promise.length!==1||Promise.prototype.then.length!==2)throw 'metadata';
if(Object.keys(p).length!==0||Object.prototype.toString.call(p)!=='[object Promise]')throw 'object';
"#, &mut NoHost).unwrap();
        assert!(runtime.has_microtasks());
        assert!(runtime
            .microtask_checkpoint(&mut NoHost)
            .unwrap()
            .is_empty());
        assert_eq!(
            runtime
                .execute("log==='executor;3;4;';", &mut NoHost)
                .unwrap()
                .to_text(),
            "true"
        );
    }

    #[test]
    fn promise_thenable_lookup_is_sync_call_is_queued_and_resolution_is_once() {
        completed(
            r#"
var log='',receiver,reads=0;
var value={get then(){log+='get;';reads++;return function(resolve,reject){if(this!==value)throw 'receiver';log+='call;';resolve(7);reject(8);resolve(9);throw 10;};}};
Promise.resolve(value).then(function(v){log+=v+';';});
log+='sync;';
var original={then:3};Promise.resolve(original).then(function(v){receiver=v===original;});
"#,
            "log==='get;sync;call;7;'&&reads===1&&receiver;",
        );
    }

    #[test]
    fn promise_rejections_preserve_values_and_getter_exceptions() {
        completed(
            r#"
var first={},second={},log='',correct=0;
new Promise(function(){throw first;}).catch(function(reason){if(reason===first)correct++;});
Promise.resolve({get then(){throw second;}}).catch(function(reason){if(reason===second)correct++;});
Promise.reject(4).then().then(undefined,function(reason){log+=reason;return 5;}).then(function(value){log+=value;});
Promise.resolve(1).then(function(){throw first;}).catch(function(reason){if(reason===first)correct++;});
"#,
            "correct===3&&log==='45';",
        );
    }

    #[test]
    fn promise_self_resolution_and_chaining_cycles_reject() {
        completed(
            r#"
var resolve,seen=0;
var p=new Promise(function(r){resolve=r;});resolve(p);
p.catch(function(error){if(error.name==='TypeError')seen++;});
var q=Promise.resolve(1).then(function(){return q;});q.catch(function(error){if(error.name==='TypeError')seen++;});
"#,
            "seen===2;",
        );
    }

    #[test]
    fn promise_adoption_preserves_async_order_and_resolution_lock() {
        completed(
            r#"
var settle,log='';var source=new Promise(function(resolve){settle=resolve;});
var outer=new Promise(function(resolve,reject){resolve(source);reject('wrong');});
outer.then(function(value){log+='outer'+value+';';});
source.then(function(value){log+='source'+value+';';});
queueMicrotask(function(){log+='micro;';});settle(6);log+='sync;';
"#,
            "log==='sync;micro;source6;outer6;';",
        );
    }

    #[test]
    fn promise_finally_waits_and_preserves_or_replaces_completion() {
        completed(
            r#"
var log='',seen=0;
Promise.resolve(5).finally(function(){log+='cleanup;';return {then:function(resolve){log+='wait;';resolve(99);}};}).then(function(value){if(value===5)seen++;});
Promise.reject(6).finally(function(){return 8;}).catch(function(value){if(value===6)seen++;});
Promise.resolve(7).finally(function(){throw 9;}).catch(function(value){if(value===9)seen++;});
Promise.resolve(8).finally(4).then(function(value){if(value===8)seen++;});
Promise.reject(9).finally(function(){return Promise.reject(10);}).catch(function(value){if(value===10)seen++;});
"#,
            "seen===5&&log==='cleanup;wait;';",
        );
    }

    #[test]
    fn promise_generic_constructors_and_species_preserve_order_and_receiver() {
        completed(
            r#"
var log='',seen,returned;
function C(executor){log+='construct;';executor(function(value){log+='resolve'+value+';';},function(reason){log+='reject'+reason+';';});this.custom=true;}
var result=Promise.resolve.call(C,3);if(!result.custom)throw 'generic resolve';
var p=Promise.resolve(4);p.constructor={get [Symbol.species](){log+='species;';return C;}};
returned=p.then(function(value){log+='handler;';return value+1;});
if(!returned.custom||Promise[Symbol.species]!==Promise)throw 'species';
var getter=Object.getOwnPropertyDescriptor(Promise,Symbol.species).get;if(getter.call(C)!==C)throw 'getter receiver';
Number.prototype.then=function(a,b){seen=this.valueOf();return b;};
if(Promise.prototype.catch.call(3,9)!==9)throw 'generic catch';
"#,
            "seen===3&&log==='construct;resolve3;species;construct;handler;resolve5;';",
        );
    }

    #[test]
    fn promise_reaction_without_handler_has_no_reporting_realm() {
        let mut runtime = Runtime::for_capacity_test();
        let child = runtime.allocate_intrinsic_realm().unwrap();
        let child_handler = runtime.with_intrinsic_realm(Some(child), |runtime| {
            runtime.execute("(function (value) { return value; });", &mut NoHost).map_err(Fault::new)
        }).unwrap();
        runtime.define_global("childHandler", child_handler).unwrap();
        runtime.execute(r#"
var trace='';
function Custom(executor) {
    executor(function(value){trace+=value;throw 'capability boom';},function(){});
}
var p=Promise.resolve(1),q=Promise.resolve(2),r=Promise.resolve(3);
p.constructor=q.constructor=r.constructor={[Symbol.species]:Custom};
p.then(null);
q.then(function(value){return value;});
r.then(childHandler);
queueMicrotask(function(){trace+='tail';});
"#, &mut NoHost).unwrap();
        let mut queued = runtime.promises.jobs.iter();
        assert!(matches!(queued.next(), Some((JobRealm::NoRealm, _))));
        assert!(matches!(queued.next(), Some((JobRealm::Designated(None), _))));
        assert!(matches!(queued.next(), Some((JobRealm::Designated(Some(realm)), _)) if *realm == child));
        let diagnostics = runtime.microtask_checkpoint(&mut NoHost).unwrap();
        assert_eq!(diagnostics.len(), 2, "{diagnostics:?}");
        assert!(diagnostics.iter().all(|message| message.contains("capability boom")));
        assert_eq!(runtime.active_realm, None);
        assert_eq!(runtime.execute("trace;", &mut NoHost).unwrap().to_text(), "123tail");
    }

    #[test]
    fn promise_reaction_without_handler_preserves_fatal_cancellation() {
        let mut runtime = Runtime::for_test();
        runtime.execute(r#"
var trace='';
function Custom(executor){
    executor(function(){trace+='entered';while(true){}},function(){});
}
var pending=Promise.resolve(1);
pending.constructor={[Symbol.species]:Custom};
pending.then();
queueMicrotask(function(){trace+='stale';});
"#, &mut NoHost).unwrap();
        let diagnostic = runtime.microtask_checkpoint(&mut NoHost).unwrap_err();
        assert!(diagnostic.contains("limit"), "{diagnostic}");
        assert!(!runtime.has_microtasks());
        assert_eq!(runtime.transient_roots.active_job_registrations, 0);
        runtime.begin_job();
        runtime.execute("queueMicrotask(function(){trace+='recovered';});", &mut NoHost).unwrap();
        assert!(runtime.microtask_checkpoint(&mut NoHost).unwrap().is_empty());
        assert_eq!(runtime.execute("trace;", &mut NoHost).unwrap().to_text(), "enteredrecovered");
    }

    #[test]
    fn promise_constructor_and_method_errors_are_catchable_and_ordered() {
        completed(
            r#"
var seen=0;
try{Promise(function(){});}catch(e){if(e.name==='TypeError')seen++;}
try{new Promise(3);}catch(e){if(e.name==='TypeError')seen++;}
try{Promise.prototype.then.call({});}catch(e){if(e.name==='TypeError')seen++;}
try{queueMicrotask(3);}catch(e){if(e.name==='TypeError')seen++;}
try{Promise.resolve.call(3,4);}catch(e){if(e.name==='TypeError')seen++;}
try{Promise.resolve.call(()=>0,4);}catch(e){if(e.name==='TypeError')seen++;}
var p=Promise.resolve(2);p.constructor=3;try{p.then();}catch(e){if(e.name==='TypeError')seen++;}
function C(executor){executor(undefined,undefined);executor(function(){},function(){});}
if(!(Promise.resolve.call(C,2) instanceof C))throw 'undefined capability values';
"#,
            "seen===7;",
        );
    }

    #[test]
    fn promise_queue_order_nested_jobs_and_unhandled_reporting_are_bounded() {
        let mut runtime = Runtime::for_test();
        runtime.execute(r#"
var log='';
queueMicrotask(function(){log+='a';queueMicrotask(function(){log+='d';});throw 'oops';});
Promise.resolve(1).then(function(){log+='b';});queueMicrotask(function(){log+='c';});
Promise.reject('unhandled');var handled=Promise.reject('handled');queueMicrotask(function(){handled.catch(function(){});});
"#,&mut NoHost).unwrap();
        let messages = runtime.microtask_checkpoint(&mut NoHost).unwrap();
        assert_eq!(messages.len(), 2, "{messages:?}");
        assert!(messages[0].contains("oops"));
        assert!(messages[1].contains("unhandled"));
        assert!(runtime
            .microtask_checkpoint(&mut NoHost)
            .unwrap()
            .is_empty());
        assert_eq!(
            runtime
                .execute("log==='abcd';", &mut NoHost)
                .unwrap()
                .to_text(),
            "true"
        );
    }

    #[test]
    fn promise_cancellation_removes_queued_and_pending_reactions() {
        let mut runtime = Runtime::for_test();
        runtime.execute("var log='',resolve;var p=new Promise(function(r){resolve=r;});p.then(function(){log+='old';});queueMicrotask(function(){log+='queued';});",&mut NoHost).unwrap();
        runtime.cancel_microtasks();
        runtime.begin_job();
        runtime
            .execute(
                "resolve(3);Promise.resolve(1).then(function(){log+='new';});",
                &mut NoHost,
            )
            .unwrap();
        assert!(runtime
            .microtask_checkpoint(&mut NoHost)
            .unwrap()
            .is_empty());
        assert_eq!(
            runtime
                .execute("log==='new';", &mut NoHost)
                .unwrap()
                .to_text(),
            "true"
        );
    }

    #[test]
    fn promise_fatal_faults_cancel_callbacks_without_becoming_rejections() {
        let mut runtime = Runtime::for_test();
        runtime.execute("var caught=false,finalized=false,called=false;Promise.resolve(1).then(function(){try{while(true){}}catch(e){caught=true;}finally{finalized=true;}}).catch(function(){caught=true;});queueMicrotask(function(){called=true;});",&mut NoHost).unwrap();
        assert!(runtime
            .microtask_checkpoint(&mut NoHost)
            .unwrap_err()
            .contains("limit"));
        assert!(!runtime.has_microtasks());
        runtime.begin_job();
        assert_eq!(
            runtime
                .execute("!caught&&!finalized&&!called;", &mut NoHost)
                .unwrap()
                .to_text(),
            "true"
        );
        runtime
            .execute("queueMicrotask(function(){called=true;});", &mut NoHost)
            .unwrap();
        assert!(runtime
            .execute("while(true){};", &mut NoHost)
            .unwrap_err()
            .contains("limit"));
        assert!(!runtime.has_microtasks());
    }

    #[test]
    fn promise_microtask_queue_and_checkpoint_limits_remain_fatal() {
        for source in [
            "var called=false;function f(){called=true;}try{for(var i=0;i<1025;i++)queueMicrotask(f);}catch(e){called=true;}finally{called=true;}",
            "var called=false;function f(){queueMicrotask(f);}queueMicrotask(f);"
        ] {
            let mut runtime=Runtime::for_test();
            let error=match runtime.execute(source,&mut NoHost) { Err(error)=>error,Ok(_)=>runtime.microtask_checkpoint(&mut NoHost).unwrap_err() };
            assert!(error.contains("limit"),"{error}");
            assert!(!runtime.has_microtasks());
            runtime.begin_job();
            assert_eq!(runtime.execute("!called;",&mut NoHost).unwrap().to_text(),"true");
        }
    }

    #[test]
    fn promise_host_assimilation_gate_runs_before_native_lookup() {
        let mut runtime = Runtime::for_test();
        runtime.define_global("opaque", Value::Host(7)).unwrap();
        let error=runtime.execute("var called=false;try{Promise.resolve(opaque);}catch(e){called=true;}finally{called=true;}",&mut NoHost).unwrap_err();
        assert!(
            error.contains("Native host Promise assimilation"),
            "{error}"
        );
        runtime.begin_job();
        assert_eq!(
            runtime.execute("!called;", &mut NoHost).unwrap().to_text(),
            "true"
        );
    }

    #[test]
    fn promise_retained_strings_are_accounted_and_reaction_storage_is_released() {
        let mut runtime = Runtime::for_test();
        let before = runtime.value_bytes;
        runtime
            .execute(
                "var p=Promise.resolve('hello');p.then(function(value){return value+'!';});",
                &mut NoHost,
            )
            .unwrap();
        assert!(runtime.value_bytes > before);
        let capacity = runtime.promises.jobs.capacity();
        assert!(runtime
            .microtask_checkpoint(&mut NoHost)
            .unwrap()
            .is_empty());
        assert_eq!(runtime.promises.jobs.capacity(),capacity);
        assert_eq!(runtime.promises.reactions, 0);
        assert!(runtime.promises.jobs.is_empty());
        let before=runtime.value_bytes;
        runtime.cancel_microtasks();
        assert_eq!(runtime.value_bytes,before-capacity*std::mem::size_of::<QueuedJob>());
    }
    #[test]
    fn promise_all_preserves_input_order_and_dense_holes() {
        completed(
            r#"
var first=Promise.withResolvers(),second=Promise.withResolvers(),out,holes;
Promise.all([first.promise,2,second.promise]).then(function(values){out=values.join(',');});
Promise.all([,4]).then(function(values){holes=values.length===2&&Object.hasOwn(values,'0')&&values[0]===undefined;});
second.resolve(3);first.resolve(1);
"#,
            "out==='1,2,3'&&holes;",
        );
    }

    #[test]
    fn promise_race_and_empty_combinators_keep_their_settlement_rules() {
        completed(
            r#"
var log='',empty=false;
Promise.race([]).then(function(){empty=true;},function(){empty=true;});
Promise.all([]).then(function(values){log+='all'+values.length+';';});
Promise.allSettled([]).then(function(values){log+='settled'+values.length+';';});
Promise.any([]).catch(function(error){if(!(error instanceof AggregateError)||!(error instanceof Error))throw 'error prototype';log+='any'+error.errors.length+';';});
Promise.race([Promise.reject(3),4]).catch(function(reason){log+='race'+reason+';';});
"#,
            "!empty&&log==='all0;settled0;any0;race3;';",
        );
    }

    #[test]
    fn promise_all_settled_and_any_keep_values_errors_and_input_order() {
        completed(
            r#"
var a=Promise.withResolvers(),b=Promise.withResolvers(),reason={},settled,errors,winner;
Promise.allSettled([a.promise,b.promise,3]).then(function(values){settled=values[0].status==='rejected'&&values[0].reason===reason&&values[1].status==='fulfilled'&&values[1].value===2&&values[2].value===3;});
Promise.any([Promise.reject(1),Promise.reject(2)]).catch(function(error){errors=error.name==='AggregateError'&&error.errors.join(',')==='1,2'&&!Object.getOwnPropertyDescriptor(error,'errors').enumerable;});
Promise.any([Promise.reject(4),5]).then(function(value){winner=value;});b.resolve(2);a.reject(reason);
"#,
            "settled&&errors&&winner===5;",
        );
    }

    #[test]
    fn promise_combinators_cache_resolve_and_guard_misbehaving_callbacks() {
        completed(
            r#"
var gets=0,receivers=0;
function C(executor){var self=this;executor(function(value){self.value=value;},function(reason){self.reason=reason;});}
Object.defineProperty(C,'resolve',{configurable:true,get:function(){gets++;return function(value){if(this===C)receivers++;return {then:function(resolve,reject){resolve(value);resolve(99);reject(98);}};};}});
var all=Promise.all.call(C,[1,2]);
if(all.value.join(',')!=='1,2')throw 'all duplicate';
var settled=Promise.allSettled.call(C,[3]);
if(settled.value[0].status!=='fulfilled'||settled.value[0].value!==3)throw 'shared duplicate';
Object.defineProperty(C,'resolve',{value:function(value){return {then:function(resolve,reject){reject(value);reject(88);}};}});
var any=Promise.any.call(C,[4,5]);if(any.reason.errors.join(',')!=='4,5')throw 'any duplicate';
"#,
            "gets===2&&receivers===3;",
        );
    }

    #[test]
    fn promise_combinator_abrupt_consumers_close_active_iterators_only() {
        completed(
            r#"
var closed=0,seen=0,reason={};
function C(executor){return new Promise(executor);}C.resolve=function(){throw reason;};
var iterable={};iterable[Symbol.iterator]=function(){return {next:function(){return {value:1,done:false};},return:function(){closed++;return {};}};};
Promise.all.call(C,iterable).catch(function(value){if(value===reason)seen++;});
var failing={};failing[Symbol.iterator]=function(){return {next:function(){throw reason;},return:function(){closed+=100;return {};}};};
Promise.race(failing).catch(function(value){if(value===reason)seen++;});
Promise.all(3).catch(function(error){if(error.name==='TypeError')seen++;});
"#,
            "closed===1&&seen===3;",
        );
    }

    #[test]
    fn promise_with_resolvers_and_aggregate_error_have_real_properties() {
        completed(
            r#"
var pair=Promise.withResolvers(),seen;
if(Object.keys(pair).join(',')!=='promise,resolve,reject'||Promise.withResolvers.length!==0)throw 'record';
pair.promise.then(function(value){seen=value;});pair.resolve(8);pair.reject(9);
var log='',cause={};var errors={};errors[Symbol.iterator]=function(){log+='iterate;';return [1,2].values();};
var message={toString:function(){log+='message;';return 'bad';}};
var options={get cause(){log+='cause;';return cause;}};
var error=new AggregateError(errors,message,options);
if(error.errors.join(',')!=='1,2'||error.message!=='bad'||error.cause!==cause||!(error instanceof AggregateError)||!(error instanceof Error))throw 'fields';
if(AggregateError.length!==2||Object.getPrototypeOf(AggregateError)!==Error||Object.keys(error).length!==0)throw 'metadata';
"#,
            "seen===8&&log==='message;cause;iterate;';",
        );
    }

    #[test]
    fn promise_try_follows_current_callback_order_and_resolve_identity() {
        completed(
            r#"
var log='',seen=0;
function C(executor){log+='constructor;';executor(function(value){log+='resolve'+value+';';},function(reason){log+='reject'+reason+';';});}
Promise.try.call(C,function(a,b){'use strict';if(this!==undefined)throw 'receiver';log+='callback;';return a+b;},2,3);
var p=Promise.resolve(8);if(Promise.try(function(){return p;})!==p)throw 'identity';
Promise.try(function(){throw 6;}).catch(function(reason){if(reason===6)seen++;});
Promise.try(3).catch(function(error){if(error.name==='TypeError')seen++;});
var order='';try{Promise.try.call({},function(){order+='callback';return 3;});}catch(e){if(e.name==='TypeError')order+='error';}
if(order!=='callbackerror')throw 'invalid constructor order';
"#,
            "seen===2&&log==='callback;constructor;resolve5;';",
        );
    }

    #[test]
    fn promise_combinators_and_try_do_not_catch_resource_or_host_failures() {
        for source in [
            "var called=false;try{Promise.all(opaque).catch(function(){called=true;});}catch(e){called=true;}finally{called=true;}",
            "var called=false;try{Promise.try(function(){while(true){}}).catch(function(){called=true;});}catch(e){called=true;}finally{called=true;}",
            "var called=false;function C(executor){executor(function(){called=true;},function(){called=true;});}C.resolve=function(value){return {then:function(){}};};try{Promise.all.call(C,Array(4097));}catch(e){called=true;}finally{called=true;}"
        ] {
            let mut runtime=Runtime::for_test();runtime.define_global("opaque",Value::Host(4)).unwrap();
            let error=runtime.execute(source,&mut NoHost).unwrap_err();
            assert!(error.contains("limit")||error.contains("Host-object iteration"),"{error}");
            runtime.begin_job();assert_eq!(runtime.execute("!called;",&mut NoHost).unwrap().to_text(),"true");
        }
    }

    #[test]
    fn promise_all_and_all_settled_preserve_the_original_error_when_close_throws() {
        completed(
            r#"
    var closed=0,seen=0,original={},later={};
    function C(executor){return new Promise(executor);}
    C.resolve=function(){throw original;};
    var source={};
    source[Symbol.iterator]=function(){
        return {next:function(){return {value:5,done:false};},return:function(){closed++;throw later;}};
    };
    function rejected(e){if(e===original)seen++;}
    Promise.all.call(C,source).catch(rejected);
    Promise.allSettled.call(C,source).catch(rejected);
    "#,
            "closed===2&&seen===2;",
        );
    }

    #[test]
    fn promise_race_and_any_cache_resolve_and_close_on_second_item_failure() {
        completed(
            r#"
    var log='',reason={},seen=0;
    function C(executor){return new Promise(executor);}
    Object.defineProperty(C,'resolve',{get:function(){
        log+='r';return function(v){
            if(this!==C)throw 'receiver';
            log+=v;if(v===2)throw reason;
            return {then:function(){}};
        };
    }});
    var source={};
    source[Symbol.iterator]=function(){
        log+='i';var i=0;
        return {next:function(){return {value:++i,done:i>2};},return:function(){log+='c';return {};}};
    };
    function rejected(e){if(e===reason)seen++;}
    Promise.race.call(C,source).catch(rejected);
    Promise.any.call(C,source).catch(rejected);
    "#,
            "log==='ri12cri12c'&&seen===2;",
        );
    }

    #[test]
    fn promise_try_refuses_primitives_before_callback_and_with_resolvers_uses_the_constructor() {
        completed(
            r#"
    var log='',count=0;
    for(var receiver of [undefined,null,0,false,'x',Symbol('s')]){
        try{Promise.try.call(receiver,function(){log+='callback';});}catch(e){if(e instanceof TypeError)count++;}
    }
    function resolve(v){log+='r'+v;}
    function reject(v){log+='j'+v;}
    function Custom(executor){log+='c';executor(resolve,reject);}
    var pair=Promise.withResolvers.call(Custom);
    if(!(pair.promise instanceof Custom)||pair.resolve!==resolve||pair.reject!==reject)throw 'capability';
    pair.resolve(2);pair.reject(4);
    "#,
            "count===6&&log==='cr2j4';",
        );
    }
}
