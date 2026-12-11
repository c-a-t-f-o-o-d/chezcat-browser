//! Script-produced value streams and their native default controller.
//! https://streams.spec.whatwg.org/#readable-stream-default-controller-class
use super::*;
use std::mem::size_of;

#[derive(Clone, Copy)]
pub(in super::super) enum ControllerStep {
    Start,
    Pull,
}

enum Status {
    Readable,
    Closed,
    Errored(Value),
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
}

impl Algorithms {
    fn reachability_edges(&self, add: &mut impl FnMut(Edge)) {
        Edge::value(&self.receiver, add);
        for function in [self.pull, self.cancel, self.size].into_iter().flatten() {
            add(Edge::Function(function));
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
}

impl Source {
    fn new(algorithms: Algorithms, high_water_mark: f64) -> Self {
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
        }
    }

    pub(super) fn reachability_edges(&self, add: &mut impl FnMut(Edge)) {
        if let Status::Errored(reason) = &self.status {
            Edge::value(reason, add);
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
            Status::Errored(_) => Value::Null,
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
            let (stream, controller) = self.prepare_fetch_values(|runtime| {
                let stream = runtime.new_body_handle(Handle::ScriptStream { controller: 0, reader: None }, None)?;
                let controller = runtime.new_body_handle(
                    Handle::DefaultController { stream }, runtime.fetch_body_stream_roots.default_controller,
                )?;
                let bytes = size_of::<Source>() + receiver.bytes();
                runtime.fetch_body_room(bytes)?;
                runtime.work(bytes)?;
                let data = runtime.objects[stream].fetch_body_stream.as_mut().unwrap();
                data.0 = Handle::ScriptStream { controller, reader: None };
                data.1 = Some(Box::new(Source::new(
                    Algorithms { receiver, pull, cancel, size }, high_water_mark,
                )));
                runtime.objects[stream].prototype = prototype;
                runtime.value_bytes += bytes;
                runtime.push_transient_value(&Value::Object(stream))?;
                Ok((stream, controller))
            })?;
            self.start_programmable_readable_stream(stream, controller, start, host)?;
            Ok(Value::Object(stream))
        })();
        self.restore_transient_marker(marker);
        self.call_depth -= 1;
        result
    }

    fn programmable_source(&self, stream: usize) -> &Source {
        self.objects[stream].fetch_body_stream.as_ref().unwrap().1.as_deref().unwrap()
    }

    fn programmable_source_mut(&mut self, stream: usize) -> &mut Source {
        self.objects[stream].fetch_body_stream.as_mut().unwrap().1.as_deref_mut().unwrap()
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

    fn programmable_callback_promise(
        &mut self, result: Result<Value, Fault>, host: &mut dyn Host,
    ) -> Result<usize, Fault> {
        let completion = result.and_then(|value| self.promise_for_await(value, host));
        match completion {
            Ok(promise) => Ok(promise),
            Err(error) => self.with_promise_exception(error, |runtime, reason| {
                let promise = runtime.new_stream_reader_promise(false)?;
                runtime.mark_stream_closed_handled(promise);
                runtime.promise_settle(promise, reason, true)?;
                Ok(promise)
            }),
        }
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
        let Some(pull) = algorithms.pull else { return Ok(()) };
        let receiver = algorithms.receiver.clone();
        let receiver = self.copy_value(&receiver)?;
        let Some(Handle::ScriptStream { controller, .. }) = self.body_handle(stream) else { unreachable!() };
        self.programmable_source_mut(stream).pulling = true;
        let completion = self.call_value(Value::Function(pull), &[Value::Object(controller)], receiver, host);
        // Callback exceptions become Promise rejection. The error reaction
        // runs from the same FIFO as successful pull continuations.
        let promise = self.programmable_callback_promise(completion, host)?;
        self.observe_stream_controller(promise, stream, ControllerStep::Pull)
    }

    pub(in super::super) fn continue_programmable_readable_stream(
        &mut self, stream: usize, action: ControllerStep, rejection: Option<Value>, host: &mut dyn Host,
    ) -> Result<(), Fault> {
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
                    self.finish_programmable_stream(stream, Some(reason), host)?;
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

    fn enqueue_programmable_stream(
        &mut self, stream: usize, value: &Value, host: &mut dyn Host,
    ) -> Result<(), Fault> {
        let source = self.programmable_source(stream);
        if !source.can_enqueue() {
            return Err(type_error("ReadableStream is no longer open for writing."));
        }
        if let Some(&promise) = source.reads.first() {
            let marker = self.transient_marker();
            let result = (|| {
                self.push_transient_value(&Value::Object(promise))?;
                let result = self.prepare_programmable_read_result(promise, value, false)?;
                self.push_transient_value(&result)?;
                self.work(self.programmable_source(stream).reads.len())?;
                self.programmable_source_mut(stream).reads.remove(0);
                self.resolve_stream_result(promise, result, host)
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
            let size = match size {
                Ok(size) => size,
                Err(fault) => {
                    return self.with_promise_exception(fault, |runtime, reason| {
                        let thrown = runtime.copy_value(&reason)?;
                        runtime.finish_programmable_stream(stream, Some(reason), host)?;
                        Err(Fault::thrown(thrown))
                    });
                }
            };
            if !matches!(self.programmable_source(stream).status, Status::Readable) {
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
            runtime.prepare_fetch_values(|runtime| runtime.new_body_read_result(value, done))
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
            self.value_bytes -= reads.capacity() * size_of::<usize>();
            result
        })();
        self.restore_transient_marker(marker);
        result
    }

    fn finish_programmable_stream(
        &mut self, stream: usize, reason: Option<Value>, host: &mut dyn Host,
    ) -> Result<(), Fault> {
        let source = self.programmable_source(stream);
        if !matches!(source.status, Status::Readable) {
            return Ok(());
        }
        let bytes = source.queue_bytes();
        let algorithms = source.algorithms.as_ref().map_or(0, |value| value.receiver.bytes());
        let retained = reason.as_ref().map_or(0, Value::bytes);
        let work = source.queue.len().saturating_add(retained);
        if self.value_bytes - bytes - algorithms + retained > self.limits.heap.retained_values {
            return Err(Fault::new("ReadableStream error reason exceeds retained allowance."));
        }
        self.work(work)?;
        let Some(Handle::ScriptStream { reader, .. }) = self.body_handle(stream) else { unreachable!() };
        self.with_programmable_reads(stream, |_| Ok(()), |runtime, (), reads| {
            runtime.value_bytes = runtime.value_bytes - bytes - algorithms + retained;
            let source = runtime.programmable_source_mut(stream);
            source.queue = Vec::new();
            source.total_size = 0.0;
            source.queued_payload = 0;
            source.algorithms = None;
            source.pull_again = false;
            source.status = reason.clone().map_or(Status::Closed, Status::Errored);
            if let Some(Handle::Reader { closed, .. }) = reader.and_then(|id| runtime.body_handle(id)) {
                let value = reason.as_ref().unwrap_or(&Value::Undefined);
                let value = runtime.copy_value(value)?;
                if reason.is_some() {
                    runtime.mark_stream_closed_handled(closed);
                }
                runtime.promise_settle(closed, value, reason.is_some())?;
            }
            for &promise in reads {
                if let Some(reason) = &reason {
                    let reason = runtime.copy_value(reason)?;
                    runtime.promise_settle(promise, reason, true)?;
                } else {
                    let value = runtime.prepare_programmable_read_result(promise, &Value::Undefined, true)?;
                    runtime.resolve_stream_result(promise, value, host)?;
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
            let status = &runtime.programmable_source(stream).status;
            let closed_now = matches!(status, Status::Closed);
            let reason = match status { Status::Errored(reason) => Some(reason.clone()), _ => None };
            let closed = runtime.new_stream_reader_promise(closed_now)?;
            if let Some(reason) = reason {
                runtime.mark_stream_closed_handled(closed);
                let result = runtime.copy_value(&reason).and_then(|reason| runtime.promise_settle(closed, reason, true));
                if let Err(error) = result {
                    runtime.discard_unexposed_stream_promise(closed);
                    return Err(error);
                }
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
        let marker = self.transient_marker();
        let result = (|| {
            let source = self.programmable_source(stream);
            let waiting = matches!(source.status, Status::Readable) && source.queue.is_empty();
            let promise = self.prepare_stream_iteration(|runtime| {
                let promise = runtime.new_stream_reader_promise(false)?;
                runtime.push_transient_value(&Value::Object(promise))?;
                if internal {
                    runtime.mark_internal_stream_result(promise);
                }
                if waiting {
                    let reads = &runtime.programmable_source(stream).reads;
                    let available = runtime.limits.heap.retained_values.saturating_sub(runtime.value_bytes);
                    let growth = super::super::limits::prepare_retained_growth(reads, 1, available)?;
                    runtime.work(if growth.added == 0 { 1 } else { reads.len().saturating_add(1) })?;
                    runtime.value_bytes += growth.added;
                    let reads = &mut runtime.programmable_source_mut(stream).reads;
                    growth.commit(reads);
                    reads.push(promise);
                }
                Ok(promise)
            })?;
            if waiting {
                self.pull_programmable_stream(stream, host)?;
                return Ok(Value::Object(promise));
            }
            let source = self.programmable_source(stream);
            match &source.status {
                Status::Closed => {
                    let result = self.prepare_programmable_read_result(promise, &Value::Undefined, true)?;
                    self.resolve_stream_result(promise, result, host)?;
                }
                Status::Errored(reason) => {
                    let reason = reason.clone();
                    let reason = self.copy_value(&reason)?;
                    self.promise_settle(promise, reason, true)?;
                }
                Status::Readable => {
                    let chunk = source.queue.first().expect("A readable nonwaiting stream has a chunk");
                    let value = chunk.value.clone();
                    let result = self.prepare_programmable_read_result(promise, &value, false)?;
                    self.push_transient_value(&result)?;
                    self.work(self.programmable_source(stream).queue.len())?;
                    let source = self.programmable_source_mut(stream);
                    let chunk = source.queue.remove(0);
                    source.queued_payload -= chunk.value.bytes();
                    source.total_size = if source.queue.is_empty() { 0.0 } else { (source.total_size - chunk.size).max(0.0) };
                    let close = source.queue.is_empty() && source.close_requested;
                    self.value_bytes -= chunk.value.bytes();
                    if close {
                        self.finish_programmable_stream(stream, None, host)?;
                    } else {
                        self.pull_programmable_stream(stream, host)?;
                    }
                    self.resolve_stream_result(promise, result, host)?;
                }
            }
            Ok(Value::Object(promise))
        })();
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
            runtime.with_intrinsic_realm(realm, |runtime| {
                if runtime.stream_promise_pending(closed) {
                    let outcome = runtime.reject_handled_stream_promise(closed);
                    if runtime.stream_promise_pending(closed) {
                        return outcome.map(|()| (closed, Ok(())));
                    }
                    Ok((closed, outcome))
                } else {
                    let closed = runtime.prepare_fetch_values(Self::new_released_stream_promise)?;
                    Ok((closed, Ok(())))
                }
            })
        }, |runtime, (closed, outcome), reads| {
            runtime.objects[stream].fetch_body_stream.as_mut().unwrap().0 =
                Handle::ScriptStream { controller, reader: None };
            runtime.objects[reader].fetch_body_stream.as_mut().unwrap().0 =
                Handle::Reader { stream: None, closed, byob: false, iteration: None };
            outcome?;
            for &promise in reads {
                let realm = runtime.objects[promise].realm;
                runtime.with_intrinsic_realm(realm, |runtime| {
                    let fault = type_error("ReadableStream reader lock was released.");
                    runtime.with_promise_exception(fault, |runtime, reason| runtime.promise_settle(promise, reason, true))
                })?;
            }
            Ok(Value::Undefined)
        })
    }

    fn cancel_programmable_stream(
        &mut self, stream: usize, reason: &Value, host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let marker = self.transient_marker();
        let result = (|| {
            let promise = self.new_stream_reader_promise(false)?;
            self.push_transient_value(&Value::Object(promise))?;
            let source = self.programmable_source(stream);
            match &source.status {
                Status::Closed => self.promise_settle(promise, Value::Undefined, false)?,
                Status::Errored(reason) => {
                    let reason = reason.clone();
                    let reason = self.copy_value(&reason)?;
                    self.promise_settle(promise, reason, true)?;
                }
                Status::Readable => {
                    let algorithms = source.algorithms.as_ref().unwrap();
                    let cancel = algorithms.cancel;
                    let receiver = algorithms.receiver.clone();
                    let receiver = self.copy_value(&receiver)?;
                    if let Some(cancel) = cancel {
                        self.push_transient_root(Edge::Function(cancel))?;
                        self.push_transient_value(&receiver)?;
                    }
                    self.finish_programmable_stream(stream, None, host)?;
                    let completion = if let Some(cancel) = cancel {
                        let reason = self.copy_value(reason)?;
                        self.call_value(Value::Function(cancel), &[reason], receiver, host)
                    } else {
                        Ok(Value::Undefined)
                    };
                    let outcome = self.programmable_callback_promise(completion, host)?;
                    self.observe_stream_iteration(outcome, promise, IterationReaction::Forward)?;
                }
            }
            Ok(Value::Object(promise))
        })();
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
        let source = self.programmable_source_mut(stream);
        if !matches!(source.status, Status::Readable)
            || (source.started && !source.pulling && source.reads.is_empty())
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
        source.status = Status::Errored(Value::Undefined);
        self.value_bytes -= queue_bytes + algorithms + reads.capacity() * size_of::<usize>();
        for &promise in &reads {
            self.retire_stream_promise_after_global_cancellation(promise);
        }
        if let Some(Handle::Reader { closed, .. }) = reader.and_then(|reader| self.body_handle(reader)) {
            self.retire_stream_promise_after_global_cancellation(closed);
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
    fn programmable_stream_releases_pending_reader_and_recovers_with_new_reader() {
        let mut runtime = Runtime::for_test();
        source(&mut runtime, r#"
            var controller, refused=[], received;
            var s=new ReadableStream({start(c){controller=c;}},{highWaterMark:0});
            var r=s.getReader();
            r.closed.catch(function(e){refused.push(e.name);});
            r.read().catch(function(e){refused.push(e.name);});
            r.releaseLock();
            var fresh=s.getReader();
            fresh.read().then(function(step){received=step.value;});
            controller.enqueue('again');
        "#);
        source(&mut runtime, r#"
            if(refused.join(',')!=='TypeError,TypeError'||received!=='again'||!s.locked)
                throw 'reader replacement lost settlement';
        "#);
    }
}
