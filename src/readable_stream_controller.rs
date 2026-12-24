//! Script-produced value streams and their native default controller.
//! https://streams.spec.whatwg.org/#readable-stream-default-controller-class
use super::*;
use std::mem::size_of;

#[derive(Clone, Copy)]
pub(in super::super) enum ControllerStep {
    Start,
    Pull,
    Writable(super::super::writable_stream::Step),
    TransformStart,
    TransformWake,
}

enum Status {
    Readable,
    Closed,
    Errored(Value, ClassicErrorVisibility),
}

struct Chunk {
    value: Value,
    size: f64,
}

struct Algorithms {
    receiver: Value,
    pull: Option<usize>,
    cancel: Option<usize>,
    size: Option<usize>,
    tee: Option<(usize, usize)>,
    transform: Option<usize>,
}

impl Algorithms {
    fn reachability_edges(&self, add: &mut impl FnMut(Edge)) {
        Edge::value(&self.receiver, add);
        for function in [self.pull, self.cancel, self.size].into_iter().flatten() {
            add(Edge::Function(function));
        }
        if let Some((reader, _)) = self.tee {
            add(Edge::Object(reader));
        }
    }
}

pub(super) struct Source {
    status: Status,
    algorithms: Option<Algorithms>,
    queue: Vec<Chunk>,
    reads: Vec<usize>,
    total_size: f64,
    queued_payload: usize,
    high_water_mark: f64,
    started: bool,
    pulling: bool,
    pull_again: bool,
    close_requested: bool,
    transform: Option<usize>,
}

impl Source {
    fn new(algorithms: Algorithms, high_water_mark: f64) -> Self {
        let transform = algorithms.transform;
        Self {
            status: Status::Readable,
            algorithms: Some(algorithms),
            queue: Vec::new(),
            reads: Vec::new(),
            total_size: 0.0,
            queued_payload: 0,
            high_water_mark,
            started: false,
            pulling: false,
            pull_again: false,
            close_requested: false,
            transform,
        }
    }

    pub(super) fn reachability_edges(&self, add: &mut impl FnMut(Edge)) {
        if let Status::Errored(reason, _) = &self.status {
            Edge::value(reason, add);
        }
        if let Some(transform) = self.transform {
            add(Edge::Object(transform));
        }
        if let Some(algorithms) = &self.algorithms {
            algorithms.reachability_edges(add);
        }
        for chunk in &self.queue {
            Edge::value(&chunk.value, add);
        }
        for &promise in &self.reads {
            add(Edge::Object(promise));
        }
    }

    fn desired_size(&self) -> Value {
        match self.status {
            Status::Readable => Value::Number(self.high_water_mark - self.total_size),
            Status::Closed => Value::Number(0.0),
            Status::Errored(..) => Value::Null,
        }
    }

    fn can_enqueue(&self) -> bool {
        matches!(self.status, Status::Readable) && !self.close_requested
    }

    fn should_pull(&self) -> bool {
        self.can_enqueue() && self.started
            && (!self.reads.is_empty() || self.high_water_mark > self.total_size)
    }

    fn queue_bytes(&self) -> usize {
        self.queue.capacity() * size_of::<Chunk>() + self.queued_payload
    }
}

impl Runtime {
    pub(super) fn initialize_readable_default_controller(&mut self, stream: usize) -> Result<usize, Fault> {
        let controller = self.new_object(None)?;
        self.store_symbol_property(
            controller, self.symbol_to_string_tag.unwrap(),
            Value::String("ReadableStreamDefaultController".into()), Some((false, false, true)),
        )?;
        let Value::Function(get) = self.native_function(
            Builtin::FetchBodyStream(Op::ControllerDesiredSize), "get desiredSize",
        )? else { unreachable!() };
        self.store_accessor_property(
            controller, "desiredSize".into(), Accessors { get: Some(get), set: None }, (true, true),
        )?;
        for (name, op) in [
            ("enqueue", Op::ControllerEnqueue), ("close", Op::ControllerClose), ("error", Op::ControllerError),
        ] {
            let method = self.native_function(Builtin::FetchBodyStream(op), name)?;
            self.store_property(controller, name.into(), method, Some((true, true, true)))?;
        }
        for (name, op, prototype) in [
            ("ReadableStream", Op::StreamConstructor, stream),
            ("ReadableStreamDefaultController", Op::ControllerConstructor, controller),
        ] {
            let constructor = self.native_function(Builtin::FetchBodyStream(op), name)?;
            self.put_binding(self.global_environment, name.into(), Some(constructor), Declaration::Var, false)?;
            self.constructor_prototype(name, Value::Object(prototype))?;
        }
        Ok(controller)
    }

    fn programmable_readable_callback(
        &mut self, dictionary: &Value, name: &str, host: &mut dyn Host,
    ) -> Result<Option<usize>, Fault> {
        if matches!(dictionary, Value::Undefined | Value::Null) {
            return Ok(None);
        }
        match self.read_property(dictionary, name, host)? {
            Value::Undefined => Ok(None),
            Value::Function(function) => {
                self.push_transient_root(Edge::Function(function))?;
                Ok(Some(function))
            }
            _ => Err(type_error("ReadableStream callback must be callable.")),
        }
    }

    pub(in super::super) fn construct_programmable_readable_stream(
        &mut self, args: &[Value], new_target: Option<usize>, host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        self.check_native_call_stack("ReadableStream constructor")?;
        self.call_depth += 1;
        let marker = self.transient_marker();
        let result = (|| {
            let receiver = args.first().unwrap_or(&Value::Undefined);
            let strategy = args.get(1).unwrap_or(&Value::Undefined);
            if !matches!(receiver, Value::Undefined | Value::Object(_) | Value::Function(_) | Value::Host(_)) {
                return Err(type_error("ReadableStream underlying source must be an object."));
            }
            if !matches!(strategy, Value::Undefined | Value::Null | Value::Object(_) | Value::Function(_) | Value::Host(_)) {
                return Err(type_error("ReadableStream strategy must be a dictionary."));
            }
            let mark = if matches!(strategy, Value::Undefined | Value::Null) {
                Value::Undefined
            } else {
                self.read_property(strategy, "highWaterMark", host)?
            };
            let high_water_mark = if matches!(mark, Value::Undefined) {
                1.0
            } else {
                let mark = self.primitive_with_hint(mark, false, host)?;
                self.work(mark.bytes())?;
                mark.script_number()?
            };
            let size = self.programmable_readable_callback(strategy, "size", host)?;
            if !matches!(receiver, Value::Undefined) {
                let auto_allocate = self.read_property(receiver, "autoAllocateChunkSize", host)?;
                if !matches!(auto_allocate, Value::Undefined) {
                    let size = self.primitive_with_hint(auto_allocate, false, host)?;
                    self.work(size.bytes())?;
                    let size = size.script_number()?.trunc();
                    if !(0.0..18_446_744_073_709_551_616.0).contains(&size) {
                        return Err(type_error("ReadableStream autoAllocateChunkSize is outside the unsigned range."));
                    }
                }
            }
            let cancel = self.programmable_readable_callback(receiver, "cancel", host)?;
            let pull = self.programmable_readable_callback(receiver, "pull", host)?;
            let start = self.programmable_readable_callback(receiver, "start", host)?;
            if !matches!(receiver, Value::Undefined) {
                let kind = self.read_property(receiver, "type", host)?;
                if !matches!(kind, Value::Undefined) {
                    let kind = self.fetch_usv(kind, host)?;
                    if kind != "bytes" {
                        return Err(type_error("Invalid ReadableStream source type."));
                    }
                    return Err(type_error("Programmable ReadableStream byte sources are not supported."));
                }
            }
            if high_water_mark.is_nan() || high_water_mark < 0.0 {
                return Err(Fault::exception("RangeError", "ReadableStream highWaterMark must be nonnegative."));
            }
            let prototype = self.deferred_instance_prototype(new_target, "ReadableStream", |runtime| {
                runtime.fetch_body_stream_roots.stream.map(Ordinary::Object)
            }, host)?;
            let receiver = self.copy_value(receiver)?;
            let algorithms = Algorithms { receiver, pull, cancel, size, tee: None, transform: None };
            let (stream, controller) = self.prepare_fetch_values(|runtime| {
                runtime.allocate_default_readable_stream(algorithms, high_water_mark, prototype)
            })?;
            self.start_programmable_readable_stream(stream, controller, start, host)?;
            Ok(Value::Object(stream))
        })();
        self.restore_transient_marker(marker);
        self.call_depth -= 1;
        result
    }

    fn allocate_default_readable_stream(
        &mut self, algorithms: Algorithms, high_water_mark: f64, prototype: Option<Ordinary>,
    ) -> Result<(usize, usize), Fault> {
        let stream = self.new_body_handle(Handle::ScriptStream { controller: 0, reader: None }, None)?;
        let controller = self.new_body_handle(
            Handle::DefaultController { stream }, self.fetch_body_stream_roots.default_controller,
        )?;
        let bytes = size_of::<Source>() + algorithms.receiver.bytes();
        self.fetch_body_room(bytes)?;
        self.work(bytes)?;
        let data = self.objects[stream].fetch_body_stream.as_mut().unwrap();
        data.0 = Handle::ScriptStream { controller, reader: None };
        data.1 = Some(Box::new(Source::new(algorithms, high_water_mark)));
        self.objects[stream].prototype = prototype;
        self.value_bytes += bytes;
        self.push_transient_value(&Value::Object(stream))?;
        Ok((stream, controller))
    }

    pub(in super::super) fn allocate_transform_readable(
        &mut self, transform: usize, pull: usize, size: Option<usize>, high_water_mark: f64,
    ) -> Result<usize, Fault> {
        let algorithms = Algorithms {
            receiver: Value::Object(transform), pull: Some(pull), cancel: None, size,
            tee: None, transform: Some(transform),
        };
        let prototype = self.fetch_body_stream_roots.stream.map(Ordinary::Object);
        self.allocate_default_readable_stream(algorithms, high_water_mark, prototype).map(|(stream, _)| stream)
    }

    pub(in super::super) fn transform_readable_has_demand(&self, stream: usize) -> bool {
        self.programmable_source(stream).should_pull()
    }

    pub(in super::super) fn transform_readable_desired_size(&self, stream: usize) -> Value {
        self.programmable_source(stream).desired_size()
    }

    pub(in super::super) fn transform_readable_failure(&mut self, stream: usize) -> Result<Option<(Value, ClassicErrorVisibility)>, Fault> {
        let Status::Errored(reason, _) = &self.programmable_source(stream).status else {
            return Ok(None);
        };
        let bytes = reason.bytes();
        self.fetch_body_room(bytes)?;
        self.work_as(bytes, WorkKind::ValueCopy)?;
        let Status::Errored(reason, visibility) = &self.programmable_source(stream).status else { unreachable!() };
        Ok(Some((reason.clone(), *visibility)))
    }

    pub(in super::super) fn transform_readable_can_enqueue(&self, stream: usize) -> bool {
        self.programmable_source(stream).can_enqueue()
    }

    fn programmable_source(&self, stream: usize) -> &Source {
        self.objects[stream].fetch_body_stream.as_ref().unwrap().1.as_deref().unwrap()
    }

    fn programmable_source_mut(&mut self, stream: usize) -> &mut Source {
        self.objects[stream].fetch_body_stream.as_mut().unwrap().1.as_deref_mut().unwrap()
    }

    pub(super) fn allocate_default_tee_branch(&mut self) -> Result<usize, Fault> {
        let algorithms = Algorithms {
            receiver: Value::Undefined, pull: None, cancel: None, size: None, tee: None, transform: None,
        };
        let prototype = self.fetch_body_stream_roots.stream.map(Ordinary::Object);
        self.allocate_default_readable_stream(algorithms, 1.0, prototype).map(|(stream, _)| stream)
    }

    pub(super) fn attach_default_tee_branch(&mut self, stream: usize, reader: usize, index: usize) {
        self.programmable_source_mut(stream).algorithms.as_mut().unwrap().tee = Some((reader, index));
    }

    pub(super) fn activate_default_tee_branch(&mut self, stream: usize) {
        self.programmable_source_mut(stream).started = true;
    }

    pub(super) fn default_tee_branch_needs_chunk(&self, stream: usize) -> bool {
        self.programmable_source(stream).should_pull()
    }

    pub(super) fn clear_default_tee_branch(&mut self, stream: usize) {
        if let Some(algorithms) = &mut self.programmable_source_mut(stream).algorithms {
            algorithms.tee = None;
        }
    }

    pub(in super::super) fn finish_default_branch(
        &mut self, stream: usize, failure: Option<(&Value, ClassicErrorVisibility)>, host: &mut dyn Host,
    ) -> Result<(), Fault> {
        if let Some((reason, visibility)) = failure {
            let reason = self.copy_value(reason)?;
            return self.finish_programmable_stream(stream, Some((reason, visibility)), host);
        }
        if self.programmable_source(stream).queue.is_empty() {
            self.finish_programmable_stream(stream, None, host)
        } else {
            self.programmable_source_mut(stream).close_requested = true;
            Ok(())
        }
    }

    fn start_programmable_readable_stream(
        &mut self, stream: usize, controller: usize, start: Option<usize>, host: &mut dyn Host,
    ) -> Result<(), Fault> {
        let result = if let Some(start) = start {
            let source = self.programmable_source(stream).algorithms.as_ref().unwrap();
            let receiver = source.receiver.clone();
            let receiver = self.copy_value(&receiver)?;
            self.call_value(Value::Function(start), &[Value::Object(controller)], receiver, host)?
        } else {
            Value::Undefined
        };
        let promise = self.promise_for_await(result, host)?;
        self.observe_stream_controller(promise, stream, ControllerStep::Start)
    }

    fn pull_programmable_stream(&mut self, stream: usize, host: &mut dyn Host) -> Result<(), Fault> {
        let source = self.programmable_source_mut(stream);
        if !source.should_pull() {
            return Ok(());
        }
        if source.pulling {
            source.pull_again = true;
            return Ok(());
        }
        let Some(algorithms) = source.algorithms.as_ref() else { unreachable!() };
        if let Some((reader, _)) = algorithms.tee {
            return self.pull_default_stream_tee(reader, host);
        }
        let Some(pull) = algorithms.pull else { return Ok(()) };
        let receiver = algorithms.receiver.clone();
        let receiver = self.copy_value(&receiver)?;
        let Some(Handle::ScriptStream { controller, .. }) = self.body_handle(stream) else { unreachable!() };
        self.programmable_source_mut(stream).pulling = true;
        let completion = self.call_value(Value::Function(pull), &[Value::Object(controller)], receiver, host);
        // Callback exceptions become Promise rejection. The error reaction
        // runs from the same FIFO as successful pull continuations.
        let promise = self.stream_callback_promise(completion, host)?;
        self.observe_stream_controller(promise, stream, ControllerStep::Pull)
    }

    pub(in super::super) fn continue_programmable_readable_stream(
        &mut self, stream: usize, action: ControllerStep, rejection: Option<(Value, ClassicErrorVisibility)>, host: &mut dyn Host,
    ) -> Result<(), Fault> {
        if self.programmable_source(stream).transform.is_some_and(|id| !self.active_transform(id, host)) {
            return Ok(());
        }
        let source = self.programmable_source_mut(stream);
        if !matches!(source.status, Status::Readable) {
            return Ok(());
        }
        if let Some(reason) = rejection {
            return self.finish_programmable_stream(stream, Some(reason), host);
        }
        let check_again = match action {
            ControllerStep::Start => { source.started = true; true }
            ControllerStep::Pull => {
                source.pulling = false;
                std::mem::take(&mut source.pull_again)
            }
            ControllerStep::Writable(_) | ControllerStep::TransformStart | ControllerStep::TransformWake => unreachable!(),
        };
        if check_again {
            self.pull_programmable_stream(stream, host)?;
        }
        Ok(())
    }

    pub(super) fn readable_default_controller_builtin(
        &mut self, op: Op, args: &[Value], this: Value, host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let Value::Object(controller) = this else {
            return Err(type_error("Expected a ReadableStreamDefaultController."));
        };
        let Some(Handle::DefaultController { stream }) = self.body_handle(controller) else {
            return Err(type_error("Expected a ReadableStreamDefaultController."));
        };
        let value = args.first().unwrap_or(&Value::Undefined);
        match op {
            Op::ControllerDesiredSize => return Ok(self.programmable_source(stream).desired_size()),
            Op::ControllerError => {
                if matches!(self.programmable_source(stream).status, Status::Readable) {
                    let reason = self.copy_value(value)?;
                    self.finish_programmable_stream(stream, Some((reason, self.stream_rejection_source())), host)?;
                }
            }
            Op::ControllerClose => {
                let source = self.programmable_source_mut(stream);
                if !source.can_enqueue() {
                    return Err(type_error("ReadableStream is no longer open for writing."));
                }
                if source.queue.is_empty() {
                    self.finish_programmable_stream(stream, None, host)?;
                } else {
                    source.close_requested = true;
                }
            }
            Op::ControllerEnqueue => self.enqueue_programmable_stream(stream, value, host)?,
            _ => unreachable!(),
        }
        Ok(Value::Undefined)
    }

    pub(in super::super) fn enqueue_programmable_stream(
        &mut self, stream: usize, value: &Value, host: &mut dyn Host,
    ) -> Result<(), Fault> {
        let source = self.programmable_source(stream);
        if !source.can_enqueue() {
            return Err(type_error("ReadableStream is no longer open for writing."));
        }
        let transform = source.transform;
        if let Some(&promise) = source.reads.first() {
            let marker = self.transient_marker();
            let result = (|| {
                self.push_transient_value(&Value::Object(promise))?;
                self.work(self.programmable_source(stream).reads.len())?;
                let mut claimed = false;
                let outcome = self.stage_native_values(|runtime, observed| {
                    let result = runtime.prepare_programmable_read_result(promise, value, false)?;
                    runtime.programmable_source_mut(stream).reads.remove(0);
                    claimed = true;
                    runtime.resolve_stream_result_for_transform(promise, result, transform, host, observed)
                });
                if claimed && outcome.is_err() {
                    self.retire_abandoned_stream_promise(promise);
                }
                outcome
            })();
            self.restore_transient_marker(marker);
            result?;
        } else {
            let algorithm = source.algorithms.as_ref().unwrap().size;
            let size = if let Some(algorithm) = algorithm {
                let chunk = self.copy_value(value)?;
                self.call_value(Value::Function(algorithm), &[chunk], Value::Undefined, host)
                    .and_then(|size| self.primitive_with_hint(size, false, host))
                    .and_then(|size| { self.work(size.bytes())?; size.script_number() })
            } else {
                Ok(1.0)
            }.and_then(|size| {
                if size.is_finite() && size >= 0.0 {
                    Ok(size)
                } else {
                    Err(Fault::exception("RangeError", "ReadableStream chunk size must be finite and nonnegative."))
                }
            });
            if transform.is_some_and(|id| !self.active_transform(id, host)) {
                return Ok(());
            }
            let size = match size {
                Ok(size) => size,
                Err(fault) => {
                    let visibility = fault.classic_visibility.unwrap_or_else(|| self.stream_rejection_source());
                    return self.with_promise_exception(fault, |runtime, reason| {
                        let thrown = runtime.copy_value(&reason)?;
                        runtime.finish_programmable_stream(stream, Some((reason, visibility)), host)?;
                        Err(Fault::thrown(thrown).through_classic_source(visibility))
                    });
                }
            };
            if !self.programmable_source(stream).can_enqueue() {
                return Ok(());
            }
            let value = self.copy_value(value)?;
            let available = self.limits.heap.retained_values.checked_sub(self.value_bytes)
                .and_then(|bytes| bytes.checked_sub(value.bytes()))
                .ok_or_else(|| Fault::new("ReadableStream value queue allowance exhausted."))?;
            let queue = &self.programmable_source(stream).queue;
            let growth = super::super::limits::prepare_retained_growth(queue, 1, available)?;
            self.work(if growth.added == 0 { 1 } else { queue.len().saturating_add(1) })?;
            self.value_bytes += growth.added + value.bytes();
            let source = self.programmable_source_mut(stream);
            growth.commit(&mut source.queue);
            source.queued_payload += value.bytes();
            source.queue.push(Chunk { size, value });
            source.total_size += size;
        }
        self.pull_programmable_stream(stream, host)
    }

    fn prepare_programmable_read_result(
        &mut self, promise: usize, value: &Value, done: bool,
    ) -> Result<Value, Fault> {
        let realm = self.objects[promise].realm;
        self.with_intrinsic_realm(realm, |runtime| {
            let value = runtime.copy_value(value)?;
            runtime.prepare_fetch_values(|runtime| {
                let record = runtime.new_body_read_result(value, done)?;
                runtime.push_transient_value(&record)?;
                Ok(record)
            })
        })
    }

    fn with_programmable_reads<A, T>(
        &mut self, stream: usize,
        prepare: impl FnOnce(&mut Self) -> Result<A, Fault>,
        settle: impl FnOnce(&mut Self, A, &[usize]) -> Result<T, Fault>,
    ) -> Result<T, Fault> {
        let marker = self.transient_marker();
        let result = (|| {
            for index in 0..self.programmable_source(stream).reads.len() {
                let promise = self.programmable_source(stream).reads[index];
                self.push_transient_value(&Value::Object(promise))?;
            }
            let admission = prepare(self)?;
            let reads = std::mem::take(&mut self.programmable_source_mut(stream).reads);
            let result = settle(self, admission, &reads);
            if result.is_err() {
                // Ownership has transferred out of the source. A fatal
                // refusal must retire even the reads not yet visited.
                for &promise in &reads {
                    self.retire_abandoned_stream_promise(promise);
                }
            }
            self.value_bytes -= reads.capacity() * size_of::<usize>();
            result
        })();
        self.restore_transient_marker(marker);
        result
    }

    fn finish_programmable_stream(
        &mut self, stream: usize, reason: Option<(Value, ClassicErrorVisibility)>, host: &mut dyn Host,
    ) -> Result<(), Fault> {
        self.commit_programmable_finish(stream, reason, &mut true, host)
    }

    fn commit_programmable_finish(
        &mut self, stream: usize, reason: Option<(Value, ClassicErrorVisibility)>,
        retain: &mut bool, host: &mut dyn Host,
    ) -> Result<(), Fault> {
        let source = self.programmable_source(stream);
        if !matches!(source.status, Status::Readable) {
            return Ok(());
        }
        let bytes = source.queue_bytes();
        let algorithms = source.algorithms.as_ref().map_or(0, |value| value.receiver.bytes());
        let tee = source.algorithms.as_ref().and_then(|algorithms| algorithms.tee).map(|(tee, _)| tee);
        let transform = source.transform;
        let retained = reason.as_ref().map_or(0, |(value, _)| value.bytes());
        let work = source.queue.len().saturating_add(retained);
        if self.value_bytes - bytes - algorithms + retained > self.limits.heap.retained_values {
            return Err(Fault::new("ReadableStream error reason exceeds retained allowance."));
        }
        self.work(work)?;
        let Some(Handle::ScriptStream { reader, .. }) = self.body_handle(stream) else { unreachable!() };
        self.with_programmable_reads(stream, |_| Ok(()), |runtime, (), reads| {
            *retain = true;
            runtime.value_bytes = runtime.value_bytes - bytes - algorithms + retained;
            let source = runtime.programmable_source_mut(stream);
            source.queue = Vec::new();
            source.total_size = 0.0;
            source.queued_payload = 0;
            source.algorithms = None;
            source.pull_again = false;
            source.status = match &reason {
                Some((value, visibility)) => Status::Errored(value.clone(), *visibility),
                None => Status::Closed,
            };
            if let Some(Handle::Reader { closed, .. }) = reader.and_then(|id| runtime.body_handle(id)) {
                let outcome = if let Some((reason, visibility)) = &reason {
                    runtime.mark_stream_closed_handled(closed);
                    runtime.copy_value(reason).and_then(|reason| runtime.reject_stream_promise(closed, reason, *visibility))
                } else {
                    runtime.promise_settle(closed, Value::Undefined, false)
                };
                if outcome.is_err() {
                    runtime.retire_abandoned_stream_promise(closed);
                }
                outcome?;
            }
            for (index, &promise) in reads.iter().enumerate() {
                if tee.is_some_and(|tee| !runtime.validate_default_stream_tee(tee, host))
                    || transform.is_some_and(|id| !runtime.active_transform(id, host))
                {
                    for &pending in &reads[index..] {
                        runtime.retire_abandoned_stream_promise(pending);
                    }
                    break;
                }
                if let Some((reason, visibility)) = &reason {
                    let reason = runtime.copy_value(reason)?;
                    runtime.reject_stream_promise(promise, reason, *visibility)?;
                } else {
                    let marker = runtime.transient_marker();
                    let outcome = runtime.stage_native_values(|runtime, observed| {
                        let value = runtime.prepare_programmable_read_result(promise, &Value::Undefined, true)?;
                        runtime.resolve_stream_result_for_transform(promise, value, transform, host, observed)
                    });
                    runtime.restore_transient_marker(marker);
                    outcome?;
                }
            }
            Ok(())
        })
    }

    pub(super) fn acquire_programmable_reader(
        &mut self, stream: usize, byob: bool, prototype: Option<Ordinary>,
    ) -> Result<Value, Fault> {
        let Some(Handle::ScriptStream { controller, reader }) = self.body_handle(stream) else { unreachable!() };
        if reader.is_some() || byob {
            return Err(type_error("Default ReadableStream requires an unlocked stream and a default reader."));
        }
        let (reader, closed) = self.prepare_fetch_values(|runtime| {
            let reader = runtime.new_body_handle(
                Handle::Reader { stream: None, closed: 0, byob: false, iteration: None }, None,
            )?;
            let closed_now = matches!(runtime.programmable_source(stream).status, Status::Closed);
            let closed = runtime.new_stream_reader_promise(closed_now)?;
            let initialized = (|| {
                if let Status::Errored(reason, _) = &runtime.programmable_source(stream).status {
                    let bytes = reason.bytes();
                    runtime.fetch_body_room(bytes)?;
                    runtime.work_as(bytes, WorkKind::ValueCopy)?;
                    let Status::Errored(reason, visibility) = &runtime.programmable_source(stream).status
                    else { unreachable!() };
                    let (reason, visibility) = (reason.clone(), *visibility);
                    runtime.mark_stream_closed_handled(closed);
                    runtime.reject_stream_promise(closed, reason, visibility)?;
                }
                Ok(())
            })();
            if let Err(error) = initialized {
                runtime.discard_unexposed_stream_promise(closed);
                return Err(error);
            }
            runtime.objects[reader].prototype = prototype;
            Ok((reader, closed))
        })?;
        self.objects[reader].fetch_body_stream.as_mut().unwrap().0 =
            Handle::Reader { stream: Some(stream), closed, byob: false, iteration: None };
        self.objects[stream].fetch_body_stream.as_mut().unwrap().0 =
            Handle::ScriptStream { controller, reader: Some(reader) };
        Ok(Value::Object(reader))
    }

    fn read_programmable_stream(
        &mut self, stream: usize, internal: bool, host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        enum Read {
            Pending,
            Closed(Value),
            Errored(Value, ClassicErrorVisibility),
            Chunk(Value),
        }
        let marker = self.transient_marker();
        let result = self.stage_stream_values(|runtime, retain| {
            let transform = runtime.programmable_source(stream).transform;
            let before = (runtime.objects.checkpoint(), runtime.properties, runtime.value_bytes);
            let (promise, read) = {
                let promise = runtime.new_stream_reader_promise(false)?;
                runtime.push_transient_value(&Value::Object(promise))?;
                if internal {
                    runtime.mark_internal_stream_result(promise);
                }
                let source = runtime.programmable_source(stream);
                let read = match &source.status {
                    Status::Closed => Read::Closed(runtime.prepare_programmable_read_result(
                        promise, &Value::Undefined, true,
                    )?),
                    Status::Errored(reason, visibility) => {
                        let (reason, visibility) = (reason.clone(), *visibility);
                        Read::Errored(runtime.copy_value(&reason)?, visibility)
                    }
                    Status::Readable if !source.queue.is_empty() => {
                        let value = source.queue[0].value.clone();
                        runtime.work(source.queue.len())?;
                        Read::Chunk(runtime.prepare_programmable_read_result(promise, &value, false)?)
                    }
                    Status::Readable => {
                        let reads = &source.reads;
                        let available = runtime.limits.heap.retained_values.saturating_sub(runtime.value_bytes);
                        let growth = super::super::limits::prepare_retained_growth(reads, 1, available)?;
                        runtime.work(if growth.added == 0 { 1 } else { reads.len().saturating_add(1) })?;
                        *retain = true;
                        runtime.value_bytes += growth.added;
                        let reads = &mut runtime.programmable_source_mut(stream).reads;
                        growth.commit(reads);
                        reads.push(promise);
                        Read::Pending
                    }
                };
                (promise, read)
            };
            let mut discarded = false;
            let outcome = (|| {
                match read {
                    Read::Pending => {
                        if internal {
                            let Some(Handle::ScriptStream { reader, .. }) = runtime.body_handle(stream) else { unreachable!() };
                            if let Some(Handle::Reader { iteration: Some(output), .. }) =
                                reader.and_then(|id| runtime.body_handle(id))
                            {
                                runtime.record_pipe_pending_read(output, promise)?;
                            }
                        }
                        runtime.pull_programmable_stream(stream, host)?;
                    }
                    Read::Closed(record) => {
                        runtime.resolve_stream_result_for_transform(promise, record, transform, host, retain)?;
                    }
                    Read::Errored(reason, visibility) => runtime.reject_stream_promise(promise, reason, visibility)?,
                    Read::Chunk(record) => {
                        let end = runtime.objects.checkpoint();
                        let staged_properties = runtime.properties - before.1;
                        let staged_bytes = runtime.value_bytes - before.2;
                        let mut observed = false;
                        let settlement = (|| {
                            let source = runtime.programmable_source_mut(stream);
                            if source.close_requested && source.queue.len() == 1 {
                                runtime.commit_programmable_finish(stream, None, retain, host)?;
                            } else {
                                *retain = true;
                                let chunk = source.queue.remove(0);
                                source.queued_payload -= chunk.value.bytes();
                                source.total_size = if source.queue.is_empty() { 0.0 } else { (source.total_size - chunk.size).max(0.0) };
                                runtime.value_bytes -= chunk.value.bytes();
                                runtime.pull_programmable_stream(stream, host)?;
                            }
                            runtime.resolve_stream_result_for_transform(promise, record.clone(), transform, host, &mut observed)
                        })();
                        if settlement.is_err() && *retain && !observed {
                            runtime.discard_unexposed_stream_promise(promise);
                            if !runtime.objects.created_since(&end) {
                                runtime.objects.roll_back(&before.0, &mut runtime.free_objects);
                            } else {
                                // Pull may have published later objects. Keep
                                // those and refund the two unused payloads.
                                let Value::Object(record) = record else { unreachable!() };
                                runtime.objects[record].properties = StringProperties::new();
                                runtime.objects[promise].promise = None;
                            }
                            runtime.properties -= staged_properties;
                            runtime.value_bytes -= staged_bytes;
                            discarded = true;
                        }
                        settlement?;
                    }
                }
                *retain = true;
                Ok(Value::Object(promise))
            })();
            if *retain && outcome.is_err() && !discarded {
                runtime.retire_abandoned_stream_promise(promise);
            }
            outcome
        });
        self.restore_transient_marker(marker);
        result
    }

    fn release_programmable_reader(
        &mut self, stream: usize, reader: usize,
    ) -> Result<Value, Fault> {
        let Some(Handle::Reader { closed, .. }) = self.body_handle(reader) else { unreachable!() };
        let Some(Handle::ScriptStream { controller, reader: Some(locked) }) = self.body_handle(stream)
        else { unreachable!() };
        debug_assert_eq!(locked, reader);
        let realm = self.objects[reader].realm;
        self.with_programmable_reads(stream, |runtime| {
            runtime.with_intrinsic_realm(realm, |runtime| runtime.prepare_stream_iteration(|runtime| {
                let released_error = || type_error("ReadableStream reader lock was released.");
                let reason = if runtime.programmable_source(stream).reads.is_empty() {
                    Value::Undefined
                } else {
                    runtime.with_promise_exception(released_error(), |runtime, reason| {
                        runtime.push_transient_value(&reason)?;
                        Ok(reason)
                    })?
                };
                if runtime.stream_promise_pending(closed) {
                    let closed_reason = runtime.with_promise_exception(released_error(), |runtime, reason| {
                        runtime.push_transient_value(&reason)?;
                        Ok(reason)
                    })?;
                    Ok((closed, Some(closed_reason), reason))
                } else {
                    let closed = runtime.new_released_stream_promise()?;
                    Ok((closed, None, reason))
                }
            }))
        }, |runtime, (closed, closed_reason, reason), reads| {
            runtime.objects[stream].fetch_body_stream.as_mut().unwrap().0 =
                Handle::ScriptStream { controller, reader: None };
            runtime.objects[reader].fetch_body_stream.as_mut().unwrap().0 =
                Handle::Reader { stream: None, closed, byob: false, iteration: None };
            if let Some(closed_reason) = closed_reason {
                runtime.mark_stream_closed_handled(closed);
                let outcome = runtime.promise_settle(closed, closed_reason, true);
                if outcome.is_err() {
                    runtime.retire_abandoned_stream_promise(closed);
                }
                outcome?;
            }
            for &promise in reads {
                runtime.promise_settle(promise, reason.clone(), true)?;
            }
            Ok(Value::Undefined)
        })
    }

    fn cancel_programmable_stream(
        &mut self, stream: usize, reason: &Value, host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        enum Cancel {
            Closed,
            Errored(Value, ClassicErrorVisibility),
            Open(Option<(usize, Value, Value)>),
            Tee { reader: usize, branch: usize, reason: Value },
            Transform { stream: usize, reason: Value },
        }
        let marker = self.transient_marker();
        let result = self.stage_stream_values(|runtime, retain| {
            let (promise, cancel) = {
                let promise = runtime.new_stream_reader_promise(false)?;
                runtime.push_transient_value(&Value::Object(promise))?;
                let source = runtime.programmable_source(stream);
                let cancel = match &source.status {
                    Status::Closed => Cancel::Closed,
                    Status::Errored(reason, visibility) => {
                        let (reason, visibility) = (reason.clone(), *visibility);
                        Cancel::Errored(runtime.copy_value(&reason)?, visibility)
                    }
                    Status::Readable => {
                        let algorithms = source.algorithms.as_ref().unwrap();
                        if let Some((reader, branch)) = algorithms.tee {
                            let reason = runtime.copy_value(reason)?;
                            runtime.push_transient_value(&Value::Object(reader))?;
                            runtime.push_transient_value(&reason)?;
                            Cancel::Tee { reader, branch, reason }
                        } else if let Some(transform) = algorithms.transform {
                            let reason = runtime.copy_value(reason)?;
                            runtime.push_transient_value(&Value::Object(transform))?;
                            runtime.push_transient_value(&reason)?;
                            Cancel::Transform { stream: transform, reason }
                        } else if let Some(cancel) = algorithms.cancel {
                            let receiver = algorithms.receiver.clone();
                            let receiver = runtime.copy_value(&receiver)?;
                            let reason = runtime.copy_value(reason)?;
                            runtime.push_transient_root(Edge::Function(cancel))?;
                            runtime.push_transient_value(&receiver)?;
                            runtime.push_transient_value(&reason)?;
                            Cancel::Open(Some((cancel, receiver, reason)))
                        } else {
                            Cancel::Open(None)
                        }
                    }
                };
                (promise, cancel)
            };
            let outcome = (|| {
                match cancel {
                    Cancel::Closed => runtime.promise_settle(promise, Value::Undefined, false)?,
                    Cancel::Errored(reason, visibility) => runtime.reject_stream_promise(promise, reason, visibility)?,
                    Cancel::Open(callback) => {
                        runtime.commit_programmable_finish(stream, None, retain, host)?;
                        let completion = if let Some((cancel, receiver, reason)) = callback {
                            runtime.call_value(Value::Function(cancel), &[reason], receiver, host)
                        } else {
                            Ok(Value::Undefined)
                        };
                        let outcome = runtime.stream_callback_promise(completion, host)?;
                        runtime.observe_stream_iteration(outcome, promise, IterationReaction::Forward)?;
                    }
                    Cancel::Tee { reader, branch, reason } => {
                        runtime.commit_programmable_finish(stream, None, retain, host)?;
                        if let Some(completion) = runtime.cancel_default_tee_branch(reader, branch, reason, host)? {
                            runtime.observe_stream_iteration(completion, promise, IterationReaction::Forward)?;
                        } else {
                            // The call has yet to return this outward Promise. Leave it
                            // without a producer so later handlers cannot observe teardown.
                            runtime.mark_stream_closed_handled(promise);
                        }
                    }
                    Cancel::Transform { stream: transform, reason } => {
                        runtime.commit_programmable_finish(stream, None, retain, host)?;
                        runtime.cancel_transform_readable(transform, promise, &reason, host)?;
                    }
                }
                *retain = true;
                Ok(Value::Object(promise))
            })();
            if *retain && outcome.is_err() {
                runtime.retire_abandoned_stream_promise(promise);
            }
            outcome
        });
        self.restore_transient_marker(marker);
        result
    }

    pub(super) fn programmable_stream_operation(
        &mut self, stream: usize, op: Op, args: &[Value], receiver: usize, host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let Some(Handle::ScriptStream { reader, .. }) = self.body_handle(stream) else { unreachable!() };
        match op {
            Op::Locked => Ok(Value::Bool(reader.is_some())),
            Op::Closed => {
                let Some(Handle::Reader { closed, .. }) = self.body_handle(receiver) else { unreachable!() };
                Ok(Value::Object(closed))
            }
            Op::Release => self.release_programmable_reader(stream, receiver),
            Op::Read | Op::ReadInternal => self.read_programmable_stream(stream, matches!(op, Op::ReadInternal), host),
            Op::CancelStream if reader.is_some() => {
                self.rejected_native_operation(type_error("Cannot cancel a locked ReadableStream."))
            }
            Op::CancelReader | Op::CancelStream => {
                let reason = args.first().unwrap_or(&Value::Undefined);
                self.cancel_programmable_stream(stream, reason, host)
            }
            _ => unreachable!(),
        }
    }

    // The runtime has removed Promise jobs and observations before calling
    // this. Retire abandoned demand without allocating or entering script.
    pub(super) fn retire_programmable_stream_work(&mut self, stream: usize, reader: Option<usize>) {
        self.retire_programmable_stream(stream, reader, false);
    }

    pub(in super::super) fn retire_default_branch(&mut self, stream: usize) {
        let Some(Handle::ScriptStream { reader, .. }) = self.body_handle(stream) else { unreachable!() };
        self.retire_programmable_stream(stream, reader, true);
    }

    fn retire_programmable_stream(&mut self, stream: usize, reader: Option<usize>, include_idle: bool) {
        let source = self.programmable_source_mut(stream);
        if !matches!(source.status, Status::Readable)
            || (!include_idle && source.started && !source.pulling && source.reads.is_empty())
        {
            return;
        }
        let queue_bytes = source.queue_bytes();
        let algorithms = source.algorithms.take().map_or(0, |value| value.receiver.bytes());
        let reads = std::mem::take(&mut source.reads);
        source.queue = Vec::new();
        source.total_size = 0.0;
        source.queued_payload = 0;
        source.pulling = false;
        source.pull_again = false;
        source.status = Status::Errored(Value::Undefined, ClassicErrorVisibility::Muted);
        self.value_bytes -= queue_bytes + algorithms + reads.capacity() * size_of::<usize>();
        for &promise in &reads {
            self.retire_abandoned_stream_promise(promise);
        }
        if let Some(Handle::Reader { closed, .. }) = reader.and_then(|reader| self.body_handle(reader)) {
            self.retire_abandoned_stream_promise(closed);
        }
    }

    pub(super) fn discard_programmable_stream_reads(&mut self, stream: usize, controller: usize) {
        let source = self.programmable_source_mut(stream);
        let reads = std::mem::take(&mut source.reads);
        for &promise in &reads {
            self.discard_internal_stream_result(promise);
        }
        self.value_bytes -= reads.capacity() * size_of::<usize>();
        self.objects[stream].fetch_body_stream.as_mut().unwrap().0 =
            Handle::ScriptStream { controller, reader: None };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NoHost;

    impl Host for NoHost {
        fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { Err("Unexpected host read".into()) }
        fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { Err("Unexpected host write".into()) }
        fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { Err("Unexpected host call".into()) }
    }

    fn source(runtime: &mut Runtime, script: &str) {
        runtime.begin_job();
        runtime.execute(script, &mut NoHost).unwrap();
        let diagnostics = runtime.microtask_checkpoint(&mut NoHost).unwrap();
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
    }

    #[test]
    fn programmable_stream_respects_start_pull_backpressure_and_queue_strategy() {
        let mut runtime = Runtime::for_test();
        source(&mut runtime, r#"
            var controller, start, pull, pulls=0, sizes=0, results=[];
            var producer={
                start(c){controller=c;return new Promise(function(resolve){start=resolve;});},
                pull(c){
                    if(this!==producer||c!==controller)throw 'pull receiver';
                    pulls++;
                    return new Promise(function(resolve){pull=resolve;});
                }
            };
            var stream=new ReadableStream(producer,{highWaterMark:0,size(value){sizes++;return value.bytes;}});
            var reader=stream.getReader();
            if(!(stream instanceof ReadableStream)||!(controller instanceof ReadableStreamDefaultController)||
               !stream.locked||controller.desiredSize!==0)throw 'stream brands';
            reader.read().then(function(result){results.push(result.value);});
            if(pulls)throw 'pull before start';
        "#);
        source(&mut runtime, "start();");
        source(&mut runtime, r#"
            if(pulls!==1)throw 'missing first pull';
            var chunk={bytes:2}, queued={bytes:3};
            controller.enqueue(chunk);
            controller.enqueue(queued);
            if(sizes!==1||controller.desiredSize!==-3)throw 'queue size';
            reader.read().then(function(result){results.push(result.value);});
            reader.read().then(function(result){results.push(result.done);});
            if(pulls!==1||controller.desiredSize!==0)throw 'parallel pull';
            pull();
        "#);
        source(&mut runtime, r#"
            if(pulls!==2||results.length!==2||results[0]!==chunk||results[1]!==queued)
                throw 'result or second pull order';
            controller.close();
            pull();
        "#);
        source(&mut runtime, r#"
            if(!results[2]||pulls!==2||controller.desiredSize!==0)throw 'close not delivered';
            reader.releaseLock();
            if(stream.locked)throw 'lock not released';
        "#);
    }

    #[test]
    fn programmable_stream_propagates_reasons_and_async_iterator_return() {
        let mut runtime = Runtime::for_test();
        source(&mut runtime, r#"
            var cancelReason, finishCancel, final, first, token={};
            var s=new ReadableStream({
                start(c){c.enqueue('value');},
                cancel(reason){cancelReason=reason;return new Promise(function(resolve){finishCancel=resolve;});}
            });
            var it=s.values();
            it.next().then(function(step){first=step;});
            it.return(token).then(function(step){final=step;});
        "#);
        source(&mut runtime, r#"
            if(first.done||first.value!=='value'||cancelReason!==token||s.locked||final)
                throw 'iterator cancellation';
            finishCancel('ignored');
        "#);
        source(&mut runtime, r#"
            if(!final.done||final.value!==token)throw 'iterator return';
            var errorController, r=new ReadableStream({start(c){errorController=c;}}).getReader();
            var errors=[];
            r.closed.catch(function(e){errors.push(e);});
            r.read().catch(function(e){errors.push(e);});
            errorController.error(token);
            r.read().catch(function(e){errors.push(e);});
        "#);
        source(&mut runtime, r#"
            if(errorController.desiredSize!==null||errors.length!==3||
               errors[0]!==token||errors[1]!==token||errors[2]!==token)throw 'wrong stored error';
        "#);
    }

    #[test]
    fn programmable_stream_schedules_callback_failure_and_retires_abandoned_pull() {
        let mut runtime = Runtime::for_test();
        source(&mut runtime, r#"
            var controller, error, failure={};
            var stream=new ReadableStream({
                start(c){controller=c;},
                pull(){throw failure;}
            },{highWaterMark:0});
            var reader=stream.getReader();
        "#);
        source(&mut runtime, r#"
            reader.read().catch(function(e){error=e;});
            if(controller.desiredSize!==0||error)throw 'pull exception ran the error steps synchronously';
        "#);
        source(&mut runtime, r#"
            if(error!==failure||controller.desiredSize!==null)throw 'rejection did not error the stream';
            var resumePull, abandoned, stale=0;
            var pending=new ReadableStream({
                start(c){abandoned=c;},
                pull(){return new Promise(function(resolve){resumePull=resolve;});}
            },{highWaterMark:0});
            var waiting=pending.values();
            waiting.next().then(function(){stale++;},function(){stale++;});
        "#);
        runtime.cancel_microtasks();
        source(&mut runtime, r#"
            resumePull();
            if(pending.locked||abandoned.desiredSize!==null||stale)
                throw 'retired stream work still active';
        "#);
    }

    #[test]
    fn programmable_stream_refuses_read_admission_and_release_without_losing_state() {
        let mut runtime = Runtime::for_capacity_test();
        source(&mut runtime, r#"
            var controller, read, refused, stream=new ReadableStream({
                start(c){controller=c;}
            },{highWaterMark:0}), reader=stream.getReader();
        "#);
        let Value::Object(stream) = runtime.binding_value(runtime.global_environment, "stream").unwrap()
        else { unreachable!() };
        let Value::Object(reader) = runtime.binding_value(runtime.global_environment, "reader").unwrap()
        else { unreachable!() };
        let prior = runtime.value_bytes;
        runtime.new_stream_reader_promise(false).unwrap();
        let promise_bytes = runtime.value_bytes - prior;
        let before = (runtime.objects.len(), runtime.value_bytes);
        let limit = runtime.limits.heap.retained_values;
        runtime.limits.heap.retained_values = before.1 + promise_bytes;
        let refused = runtime.read_programmable_stream(stream, false, &mut NoHost);
        assert!(refused.is_err());
        assert_eq!((runtime.objects.len(), runtime.value_bytes), before);
        assert!(runtime.programmable_source(stream).reads.is_empty());
        runtime.limits.heap.retained_values = limit;

        source(&mut runtime, "read=reader.read();read.catch(function(e){refused=e.name;});");
        let before = runtime.programmable_source(stream).reads.clone();
        assert_eq!(before.len(), 1);
        let limit = runtime.limits.heap.objects;
        runtime.limits.heap.objects = runtime.objects.len();
        assert!(runtime.release_programmable_reader(stream, reader).is_err());
        assert_eq!(runtime.programmable_source(stream).reads, before);
        assert!(matches!(runtime.body_handle(stream), Some(Handle::ScriptStream { reader: Some(owner), .. }) if owner == reader));
        runtime.limits.heap.objects = limit;
        source(&mut runtime, "reader.releaseLock();");
        source(&mut runtime, "if(stream.locked||refused!=='TypeError')throw 'release retry did not reject read';");
    }

    #[test]
    fn readable_stream_tee_refused_start_releases_private_lock_and_preserves_chunk() {
        let mut runtime = Runtime::for_capacity_test();
        source(&mut runtime, r#"
            var upstream = new ReadableStream({start(c){c.enqueue('preserved');}});
        "#);
        let value = runtime.binding_value(runtime.global_environment, "upstream").unwrap();
        let Value::Object(stream) = value else { unreachable!() };
        runtime.execute(r#"
            var queued = 0;
            function countQueued(){queued++;}
            for(var i=0;i<16;i++)queueMicrotask(countQueued);
        "#, &mut NoHost).unwrap();
        let before = (runtime.objects.len(), runtime.properties, runtime.value_bytes);
        let limit = runtime.limits.capacity.promises;
        runtime.limits.capacity.promises = 16;
        let refusal = runtime.start_default_stream_tee(&value, &mut NoHost).unwrap_err();
        assert!(refusal.message.contains("Microtask queue limit"), "{refusal:?}");
        assert_eq!((runtime.objects.len(), runtime.properties, runtime.value_bytes), before);
        assert!(runtime.promises.tees.is_empty());
        assert!(matches!(runtime.body_handle(stream), Some(Handle::ScriptStream { reader: None, .. })));
        assert_eq!(runtime.programmable_source(stream).queue.len(), 1);
        runtime.limits.capacity.promises = limit;
        source(&mut runtime, r#"
            var recovered = [];
            var branches = upstream.tee();
            branches[0].getReader().read().then(function(result){recovered.push(result.value);});
            branches[1].getReader().read().then(function(result){recovered.push(result.value);});
        "#);
        source(&mut runtime, r#"
            if(queued !== 16 || recovered.join() !== 'preserved,preserved')
                throw 'tee refusal changed queued work or consumed source data';
        "#);
    }

    #[test]
    fn readable_stream_tee_retires_empty_branch_iterator_chain_and_return_wrapper() {
        let mut runtime = Runtime::for_capacity_test();
        source(&mut runtime, r#"
            var branch = new ReadableStream().tee()[0], iterator = branch.values(), callbacks = 0;
            var first = iterator.next(), returned = iterator.return('pending return payload'), last = iterator.next();
            function delivery(){callbacks++;}
            first.then(delivery, delivery);
            returned.then(delivery, delivery);
            last.then(delivery, delivery);
        "#);
        let outputs = ["first", "returned", "last"].map(|name| {
            let Value::Object(output) = runtime.binding_value(runtime.global_environment, name).unwrap()
            else { unreachable!() };
            output
        });
        assert!(outputs.iter().all(|&output| runtime.stream_promise_pending(output)));
        runtime.retire_default_stream_tees();
        assert!(outputs.iter().all(|&output| runtime.stream_promise_rejected(output)));
        source(&mut runtime, "if (branch.locked || callbacks) throw 'tee retirement exposed the iterator chain';");
    }

    #[test]
    fn programmable_stream_retires_remaining_reads_on_late_close_refusal() {
        let mut runtime = Runtime::for_capacity_test();
        source(&mut runtime, r#"
            var s=new ReadableStream({}, {highWaterMark:0}), r=s.getReader(), fulfilled=0, stale=0;
            r.read().then(function(result){if(result.done)fulfilled++;});
            r.read().then(function(){stale++;}, function(){stale++;});
        "#);
        let Value::Object(stream) = runtime.binding_value(runtime.global_environment, "s").unwrap()
        else { unreachable!() };
        let reads = runtime.programmable_source(stream).reads.clone();
        let limit = runtime.limits.heap.objects;
        // Closing frees the source object, which makes room for one result.
        runtime.fill_object_slots(0);
        assert!(runtime.finish_programmable_stream(stream, None, &mut NoHost).is_err());
        assert!(matches!(runtime.programmable_source(stream).status, Status::Closed));
        assert!(runtime.programmable_source(stream).reads.is_empty());
        assert!(reads.into_iter().all(|promise| !runtime.stream_promise_pending(promise)));
        runtime.limits.heap.objects = limit;
        source(&mut runtime, "if(stale)throw 'abandoned read reacted';");
        source(&mut runtime, "if(fulfilled!==1||stale)throw 'read retirement changed successful settlement';");
    }

    #[test]
    fn programmable_stream_rolls_back_unpublished_immediate_read() {
        let mut runtime = Runtime::for_capacity_test();
        source(&mut runtime, r#"
            var s=new ReadableStream({start(c){c.enqueue('chunk');}}), r=s.getReader();
        "#);
        let Value::Object(stream) = runtime.binding_value(runtime.global_environment, "s").unwrap()
        else { unreachable!() };
        let before = (runtime.objects.len(), runtime.properties, runtime.value_bytes);
        let limit = runtime.limits.heap.objects;
        runtime.limits.heap.objects = before.0 + 1;
        assert!(runtime.read_programmable_stream(stream, false, &mut NoHost).is_err());
        assert_eq!((runtime.objects.len(), runtime.properties, runtime.value_bytes), before);
        assert_eq!(runtime.programmable_source(stream).queue.len(), 1);
        runtime.limits.heap.objects = limit;
        source(&mut runtime, "var chunk;r.read().then(function(result){chunk=result.value;});");
        source(&mut runtime, "if(chunk!=='chunk')throw 'immediate read could not retry';");
    }

    #[test]
    fn programmable_stream_rolls_back_read_and_cancel_when_close_admission_fails() {
        for cancel in [false, true] {
            let mut runtime = Runtime::for_capacity_test();
            source(&mut runtime, r#"
                var s=new ReadableStream({start(c){c.enqueue('chunk');c.close();}}), r=s.getReader();
            "#);
            let Value::Object(stream) = runtime.binding_value(runtime.global_environment, "s").unwrap()
            else { unreachable!() };
            runtime.begin_job();
            let marker = runtime.transient_marker();
            let available = runtime.copy_bytes;
            runtime.stage_stream_values(|runtime, _| {
                let promise = runtime.new_stream_reader_promise(false)?;
                runtime.push_transient_value(&Value::Object(promise))?;
                if !cancel {
                    let value = runtime.programmable_source(stream).queue[0].value.clone();
                    runtime.work(1)?;
                    runtime.prepare_programmable_read_result(promise, &value, false)?;
                }
                Ok(())
            }).unwrap();
            let needed = available - runtime.copy_bytes;
            runtime.restore_transient_marker(marker);
            runtime.begin_job();
            runtime.copy_bytes = needed;
            let before = (runtime.objects.len(), runtime.properties, runtime.value_bytes);
            let refused = if cancel {
                runtime.cancel_programmable_stream(stream, &Value::Undefined, &mut NoHost)
            } else {
                runtime.read_programmable_stream(stream, false, &mut NoHost)
            };
            assert!(refused.is_err());
            assert_eq!(runtime.copy_bytes, 0, "failure must reach close admission");
            assert_eq!((runtime.objects.len(), runtime.properties, runtime.value_bytes), before);
            assert!(matches!(runtime.programmable_source(stream).status, Status::Readable));
            assert_eq!(runtime.programmable_source(stream).queue.len(), 1);
            source(&mut runtime, "var chunk;r.read().then(function(result){chunk=result.value;});");
            source(&mut runtime, "if(chunk!=='chunk')throw 'refused close lost the final chunk';");
        }
    }

    #[test]
    fn programmable_stream_refunds_unobserved_read_after_final_chunk_commits() {
        let mut runtime = Runtime::for_capacity_test();
        source(&mut runtime, r#"
            var s=new ReadableStream({start(c){c.enqueue('chunk');c.close();}}), r=s.getReader();
        "#);
        let Value::Object(stream) = runtime.binding_value(runtime.global_environment, "s").unwrap()
        else { unreachable!() };
        let Value::Object(reader) = runtime.binding_value(runtime.global_environment, "r").unwrap()
        else { unreachable!() };
        let Some(Handle::Reader { closed, .. }) = runtime.body_handle(reader) else { unreachable!() };
        runtime.begin_job();
        let marker = runtime.transient_marker();
        let available = runtime.steps;
        runtime.stage_stream_values(|runtime, _| {
            let promise = runtime.new_stream_reader_promise(false)?;
            runtime.push_transient_value(&Value::Object(promise))?;
            let value = runtime.programmable_source(stream).queue[0].value.clone();
            runtime.work(1)?;
            runtime.prepare_programmable_read_result(promise, &value, false)?;
            Ok(())
        }).unwrap();
        let needed = available - runtime.steps;
        runtime.restore_transient_marker(marker);
        runtime.begin_job();
        runtime.steps = needed + 1; // Allow the existing reader.closed settlement.
        let source_state = runtime.programmable_source(stream);
        let released = source_state.queue_bytes() + source_state.algorithms.as_ref().unwrap().receiver.bytes();
        let expected = (runtime.objects.len(), runtime.properties, runtime.value_bytes - released);
        assert!(runtime.read_programmable_stream(stream, false, &mut NoHost).is_err());
        assert!(matches!(runtime.programmable_source(stream).status, Status::Closed));
        assert!(!runtime.stream_promise_pending(closed));
        assert_eq!((runtime.objects.len(), runtime.properties, runtime.value_bytes), expected);
        source(&mut runtime, "var done;r.read().then(function(result){done=result.done;});");
        source(&mut runtime, "if(done!==true)throw 'refused result changed committed close';");
    }

    #[test]
    fn programmable_stream_refunds_unobserved_record_after_a_published_read_is_claimed() {
        let mut runtime = Runtime::for_capacity_test();
        source(&mut runtime, r#"
            var s=new ReadableStream({}, {highWaterMark:0}), r=s.getReader(), pending=r.read();
        "#);
        let Value::Object(stream) = runtime.binding_value(runtime.global_environment, "s").unwrap()
        else { unreachable!() };
        let promise = runtime.programmable_source(stream).reads[0];
        runtime.begin_job();
        let marker = runtime.transient_marker();
        let available = runtime.steps;
        runtime.stage_stream_values(|runtime, _| {
            runtime.push_transient_value(&Value::Object(promise))?;
            runtime.work(1)?;
            runtime.prepare_programmable_read_result(promise, &Value::Number(5.0), false)?;
            Ok(())
        }).unwrap();
        let needed = available - runtime.steps;
        runtime.restore_transient_marker(marker);
        runtime.begin_job();
        runtime.steps = needed;
        let before = (runtime.objects.len(), runtime.properties, runtime.value_bytes);
        assert!(runtime.enqueue_programmable_stream(stream, &Value::Number(5.0), &mut NoHost).is_err());
        assert!(runtime.programmable_source(stream).reads.is_empty());
        assert!(!runtime.stream_promise_pending(promise));
        assert_eq!((runtime.objects.len(), runtime.properties, runtime.value_bytes), before);
        source(&mut runtime, "var value;r.read().then(function(result){value=result.value;});");
        runtime.enqueue_programmable_stream(stream, &Value::Number(6.0), &mut NoHost).unwrap();
        source(&mut runtime, "");
        source(&mut runtime, "if(value!==6)throw 'refused record prevented a later read';");
    }

    #[test]
    fn programmable_stream_preserves_muted_rejection_across_later_read_and_cancel() {
        let mut runtime = Runtime::for_test();
        runtime.active_classic_source = Some(ClassicErrorVisibility::Muted);
        source(&mut runtime, r#"
            var secret={value:'private'};
            var s=new ReadableStream({start(){return Promise.reject(secret);}}), r=s.getReader();
        "#);
        let Value::Object(stream) = runtime.binding_value(runtime.global_environment, "s").unwrap()
        else { unreachable!() };
        assert!(matches!(runtime.programmable_source(stream).status, Status::Errored(_, ClassicErrorVisibility::Muted)));
        runtime.active_classic_source = Some(ClassicErrorVisibility::Report);
        runtime.begin_job();
        runtime.execute_owned_classic(r#"
            var readError, cancelError;
            r.read().catch(function(reason){readError=reason;});
            r.cancel().catch(function(reason){cancelError=reason;});
            r.read();
            r.cancel();
        "#, ClassicErrorVisibility::Report, None, &mut NoHost).unwrap();
        let diagnostics = runtime.microtask_checkpoint(&mut NoHost).unwrap();
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        source(&mut runtime, "if(readError!==secret||cancelError!==secret)throw 'changed explicit reason';");
    }

    #[test]
    fn programmable_stream_releases_pending_reader_and_recovers_with_new_reader() {
        let mut runtime = Runtime::for_test();
        source(&mut runtime, r#"
            var controller, refused=[], received;
            var s=new ReadableStream({start(c){controller=c;}},{highWaterMark:0});
            var r=s.getReader();
            r.closed.catch(function(e){refused.push(e.name);});
            var reasons=[];
            r.read().catch(function(e){refused.push(e.name);reasons.push(e);});
            r.read().catch(function(e){refused.push(e.name);reasons.push(e);});
            r.releaseLock();
            var fresh=s.getReader();
            fresh.read().then(function(step){received=step.value;});
            controller.enqueue('again');
        "#);
        source(&mut runtime, r#"
            if(refused.join(',')!=='TypeError,TypeError,TypeError'||reasons[0]!==reasons[1]||received!=='again'||!s.locked)
                throw 'reader replacement lost settlement';
        "#);
    }
}
