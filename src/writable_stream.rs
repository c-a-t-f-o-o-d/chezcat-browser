//! Original writable value streams and native sink callback boundaries.
//! https://streams.spec.whatwg.org/#ws-class
use super::*;
use function_reachability::Edge;
use std::mem::size_of;

#[path = "transform_stream.rs"]
mod transform_stream;
pub(super) use transform_stream::{Op as TransformOp, Stage as TransformStage};

const STREAM: &str = "WritableStream";
const WRITER: &str = "WritableStreamDefaultWriter";
const CONTROLLER: &str = "WritableStreamDefaultController";

#[derive(Clone, Copy)]
pub(super) enum Op {
    Stream,
    Writer,
    Controller,
    Locked,
    GetWriter,
    AbortStream,
    CloseStream,
    Ready,
    Closed,
    DesiredSize,
    Write,
    AbortWriter,
    CloseWriter,
    ReleaseLock,
    Signal,
    Error,
    Transform(TransformOp),
}

impl Op {
    pub(super) fn arity(self) -> usize {
        if let Self::Transform(op) = self {
            return op.arity();
        }
        usize::from(matches!(
            self, Self::Writer | Self::AbortStream | Self::Write | Self::AbortWriter | Self::Error
        ))
    }
}

#[derive(Default)]
pub(super) struct Roots {
    stream: Option<usize>,
    writer: Option<usize>,
    controller: Option<usize>,
    transform: Option<usize>,
    transform_controller: Option<usize>,
}

impl Roots {
    pub(super) fn reachability_edges(&self, add: &mut impl FnMut(Edge)) {
        for id in [self.stream, self.writer, self.controller, self.transform, self.transform_controller].into_iter().flatten() {
            add(Edge::Object(id));
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Writable,
    Erroring,
    Errored,
    Closed,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Step {
    Start,
    Write,
    Close,
    Abort,
}

struct Algorithms {
    receiver: Value,
    write: Option<usize>,
    close: Option<usize>,
    abort: Option<usize>,
    size: Option<usize>,
    transform: Option<usize>,
}

#[derive(Clone)]
struct Failure {
    reason: Value,
    visibility: ClassicErrorVisibility,
}

struct Write {
    request: usize,
    chunk: Value,
    size: f64,
}

struct Abort {
    request: usize,
    reason: Value,
    already_erroring: bool,
}

struct Sink {
    controller: usize,
    transform: Option<usize>,
    writer: Option<usize>,
    algorithms: Option<Algorithms>,
    state: State,
    failure: Option<Failure>,
    queue: Vec<Write>,
    queue_size: f64,
    queue_payload: usize,
    high_water_mark: f64,
    close: Option<usize>,
    abort: Option<Abort>,
    started: bool,
    in_flight: Option<Step>,
    backpressure: bool,
}

impl Sink {
    fn desired_size(&self) -> Value {
        match self.state {
            State::Writable => Value::Number(self.high_water_mark - self.queue_size),
            State::Closed => Value::Number(0.0),
            State::Erroring | State::Errored => Value::Null,
        }
    }

    fn reachability_edges(&self, add: &mut impl FnMut(Edge)) {
        add(Edge::Object(self.controller));
        if let Some(transform) = self.transform {
            add(Edge::Object(transform));
        }
        for id in [self.writer, self.close].into_iter().flatten() {
            add(Edge::Object(id));
        }
        if let Some(algorithms) = &self.algorithms {
            Edge::value(&algorithms.receiver, add);
            for id in [algorithms.write, algorithms.close, algorithms.abort, algorithms.size].into_iter().flatten() {
                add(Edge::Function(id));
            }
        }
        if let Some(failure) = &self.failure {
            Edge::value(&failure.reason, add);
        }
        if let Some(abort) = &self.abort {
            add(Edge::Object(abort.request));
            Edge::value(&abort.reason, add);
        }
        for write in &self.queue {
            add(Edge::Object(write.request));
            Edge::value(&write.chunk, add);
        }
    }
}

#[derive(Clone, Copy)]
struct Writer {
    stream: Option<usize>,
    ready: usize,
    closed: usize,
}

#[derive(Clone, Copy)]
struct Controller {
    stream: usize,
    abort: Option<(u32, u32)>,
}

enum Handle {
    Sink(Box<Sink>),
    Writer(Writer),
    Controller(Controller),
    Transform(Box<transform_stream::Data>),
    TransformController(usize),
}

pub(super) struct Data(Handle);

impl Data {
    pub(super) fn reachability_edges(&self, add: &mut impl FnMut(Edge)) {
        match &self.0 {
            Handle::Sink(sink) => sink.reachability_edges(add),
            Handle::Writer(writer) => {
                for id in [writer.stream, Some(writer.ready), Some(writer.closed)].into_iter().flatten() {
                    add(Edge::Object(id));
                }
            }
            Handle::Controller(controller) => add(Edge::Object(controller.stream)),
            Handle::Transform(transform) => transform.reachability_edges(add),
            Handle::TransformController(transform) => add(Edge::Object(*transform)),
        }
    }
}

fn type_error(message: &'static str) -> Fault {
    Fault::exception("TypeError", message)
}

impl Runtime {
    pub(super) fn initialize_writable_streams(&mut self) -> Result<(), Fault> {
        let stream = self.initialize_writable_interface(STREAM, Op::Stream, &[
            ("locked", Op::Locked, true),
            ("getWriter", Op::GetWriter, false),
            ("abort", Op::AbortStream, false),
            ("close", Op::CloseStream, false),
        ])?;
        let writer = self.initialize_writable_interface(WRITER, Op::Writer, &[
            ("ready", Op::Ready, true),
            ("closed", Op::Closed, true),
            ("desiredSize", Op::DesiredSize, true),
            ("write", Op::Write, false),
            ("abort", Op::AbortWriter, false),
            ("close", Op::CloseWriter, false),
            ("releaseLock", Op::ReleaseLock, false),
        ])?;
        let controller = self.initialize_writable_interface(CONTROLLER, Op::Controller, &[
            ("signal", Op::Signal, true),
            ("error", Op::Error, false),
        ])?;
        self.writable_stream_roots = Roots {
            stream: Some(stream),
            writer: Some(writer),
            controller: Some(controller),
            ..Roots::default()
        };
        self.initialize_transform_streams()
    }

    fn initialize_writable_interface(
        &mut self, interface: &'static str, constructor: Op, methods: &[(&'static str, Op, bool)],
    ) -> Result<usize, Fault> {
        let prototype = self.new_object(None)?;
        self.store_symbol_property(
            prototype, self.symbol_to_string_tag.unwrap(),
            Value::String(interface.into()), Some((false, false, true)),
        )?;
        for &(name, operation, getter) in methods {
            let builtin = Builtin::WritableStream(operation);
            if getter {
                let Value::Function(get) = self.native_function(builtin, &format!("get {name}"))?
                else { unreachable!() };
                self.store_accessor_property(
                    prototype, name.into(), Accessors { get: Some(get), set: None }, (true, true),
                )?;
            } else {
                let method = self.native_function(builtin, name)?;
                self.store_property(prototype, name.into(), method, Some((true, true, true)))?;
            }
        }
        let constructor = self.native_function(Builtin::WritableStream(constructor), interface)?;
        self.put_binding(self.global_environment, interface.into(), Some(constructor), Declaration::Var, false)?;
        self.constructor_prototype(interface, Value::Object(prototype))?;
        Ok(prototype)
    }

    fn new_writable_handle(&mut self, handle: Handle, prototype: Option<Ordinary>) -> Result<usize, Fault> {
        let bytes = size_of::<Data>() + match &handle {
            Handle::Sink(sink) => size_of::<Sink>() + sink.algorithms.as_ref().unwrap().receiver.bytes(),
            Handle::Writer(_) | Handle::Controller(_) => 0,
            Handle::Transform(transform) => size_of::<transform_stream::Data>() + transform.receiver.bytes(),
            Handle::TransformController(_) => 0,
        };
        self.fetch_body_room(bytes)?;
        self.work(bytes)?;
        let id = self.new_object(None)?;
        self.objects[id].prototype = prototype;
        self.objects[id].writable_stream = Some(Box::new(Data(handle)));
        self.value_bytes += bytes;
        Ok(id)
    }

    fn writable_handle(&self, object: usize) -> Option<&Handle> {
        self.objects.get(object)?.writable_stream.as_ref().map(|data| &data.0)
    }

    fn sink(&self, stream: usize) -> &Sink {
        let Some(Handle::Sink(sink)) = self.writable_handle(stream) else { unreachable!() };
        sink
    }

    fn sink_mut(&mut self, stream: usize) -> &mut Sink {
        let Handle::Sink(sink) = &mut self.objects[stream].writable_stream.as_mut().unwrap().0
        else { unreachable!() };
        sink
    }

    fn sink_callback(
        &mut self, dictionary: &Value, member: &str, host: &mut dyn Host,
    ) -> Result<Option<usize>, Fault> {
        if matches!(dictionary, Value::Undefined | Value::Null) {
            return Ok(None);
        }
        match self.read_property(dictionary, member, host)? {
            Value::Undefined => Ok(None),
            Value::Function(function) => {
                self.push_transient_root(Edge::Function(function))?;
                Ok(Some(function))
            }
            _ => Err(type_error("WritableStream callback must be callable.")),
        }
    }

    pub(super) fn construct_writable_interface(
        &mut self, operation: Op, args: &[Value], new_target: Option<usize>, host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        self.check_native_call_stack("WritableStream constructor")?;
        self.call_depth += 1;
        let marker = self.transient_marker();
        let result = (|| {
            match operation {
                Op::Stream => self.construct_writable_stream(args, new_target, host),
                Op::Transform(TransformOp::Constructor) => self.construct_transform_stream(args, new_target, host),
                Op::Writer => {
                    let Some(Value::Object(stream)) = args.first() else {
                        return Err(type_error("Expected a WritableStream."));
                    };
                    if !matches!(self.writable_handle(*stream), Some(Handle::Sink(_))) {
                        return Err(type_error("Expected a WritableStream."));
                    }
                    let prototype = self.deferred_instance_prototype(new_target, WRITER, |runtime| {
                        runtime.writable_stream_roots.writer.map(Ordinary::Object)
                    }, host)?;
                    self.acquire_writable_writer(*stream, prototype)
                }
                _ => Err(type_error("This writable stream interface cannot be constructed.")),
            }
        })();
        self.restore_transient_marker(marker);
        self.call_depth -= 1;
        result
    }

    fn construct_writable_stream(
        &mut self, args: &[Value], new_target: Option<usize>, host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let receiver = args.first().unwrap_or(&Value::Undefined);
        let strategy = args.get(1).unwrap_or(&Value::Undefined);
        if !matches!(receiver, Value::Undefined | Value::Object(_) | Value::Function(_) | Value::Host(_)) {
            return Err(type_error("WritableStream underlying sink must be an object."));
        }
        if !matches!(strategy, Value::Undefined | Value::Null | Value::Object(_) | Value::Function(_) | Value::Host(_)) {
            return Err(type_error("WritableStream strategy must be a dictionary."));
        }
        let mark = if matches!(strategy, Value::Undefined | Value::Null) {
            Value::Undefined
        } else {
            self.read_property(strategy, "highWaterMark", host)?
        };
        let mark = if matches!(mark, Value::Undefined) {
            1.0
        } else {
            let mark = self.primitive_with_hint(mark, false, host)?;
            self.work(mark.bytes())?;
            mark.script_number()?
        };
        let size = self.sink_callback(strategy, "size", host)?;
        let abort = self.sink_callback(receiver, "abort", host)?;
        let close = self.sink_callback(receiver, "close", host)?;
        let start = self.sink_callback(receiver, "start", host)?;
        let has_type = !matches!(receiver, Value::Undefined)
            && !matches!(self.read_property(receiver, "type", host)?, Value::Undefined);
        let write = self.sink_callback(receiver, "write", host)?;
        if has_type {
            return Err(Fault::exception("RangeError", "WritableStream sink type must be undefined."));
        }
        if mark.is_nan() || mark < 0.0 {
            return Err(Fault::exception("RangeError", "WritableStream highWaterMark must be nonnegative."));
        }
        let prototype = self.deferred_instance_prototype(new_target, STREAM, |runtime| {
            runtime.writable_stream_roots.stream.map(Ordinary::Object)
        }, host)?;
        let retained_receiver = self.copy_value(receiver)?;
        let algorithms = Algorithms { receiver: retained_receiver, write, close, abort, size, transform: None };
        let (stream, controller) = self.prepare_fetch_values(|runtime|
            runtime.allocate_writable_stream(algorithms, mark, prototype, host))?;
        let result = match start {
            Some(start) => {
                let receiver = self.copy_value(receiver)?;
                self.call_value(Value::Function(start), &[Value::Object(controller)], receiver, host)?
            }
            None => Value::Undefined,
        };
        let promise = self.promise_for_await(result, host)?;
        self.observe_writable_sink(promise, stream, Step::Start)?;
        Ok(Value::Object(stream))
    }

    fn allocate_writable_stream(
        &mut self, algorithms: Algorithms, mark: f64, prototype: Option<Ordinary>, host: &mut dyn Host,
    ) -> Result<(usize, usize), Fault> {
        let transform = algorithms.transform;
        let controller = self.new_writable_handle(
            Handle::Controller(Controller { stream: 0, abort: None }),
            self.writable_stream_roots.controller.map(Ordinary::Object),
        )?;
        let stream = self.new_writable_handle(Handle::Sink(Box::new(Sink {
            controller,
            transform,
            writer: None,
            algorithms: Some(algorithms),
            state: State::Writable,
            failure: None,
            queue: Vec::new(),
            queue_size: 0.0,
            queue_payload: 0,
            high_water_mark: mark,
            close: None,
            abort: None,
            started: false,
            in_flight: None,
            backpressure: mark == 0.0,
        })), prototype)?;
        self.push_transient_value(&Value::Object(stream))?;
        let abort = match self.browser_global {
            // A TransformStream owns these sink algorithms and never exposes the sink controller.
            Some((owner, _)) if transform.is_none() => Some(host.new_writable_abort_pair(owner).map_err(Fault::new)?),
            _ => None,
        };
        self.objects[controller].writable_stream.as_mut().unwrap().0 =
            Handle::Controller(Controller { stream, abort });
        Ok((stream, controller))
    }
}

impl Runtime {
    fn writer(&self, id: usize) -> Writer {
        let Some(Handle::Writer(writer)) = self.writable_handle(id) else { unreachable!() };
        *writer
    }

    fn writer_mut(&mut self, id: usize) -> &mut Writer {
        let Handle::Writer(writer) = &mut self.objects[id].writable_stream.as_mut().unwrap().0
        else { unreachable!() };
        writer
    }

    fn sink_writer(&self, stream: usize) -> Option<Writer> {
        self.sink(stream).writer.map(|writer| self.writer(writer))
    }

    pub(super) fn writable_stream_locked(&self, stream: usize) -> Option<bool> {
        match self.writable_handle(stream) {
            Some(Handle::Sink(sink)) => Some(sink.writer.is_some()),
            _ => None,
        }
    }

    pub(super) fn acquire_stream_pipe_writer(&mut self, stream: usize) -> Result<usize, Fault> {
        let realm = self.objects[stream].realm;
        self.with_intrinsic_realm(realm, |runtime| {
            let prototype = runtime.writable_stream_roots.writer.map(Ordinary::Object);
            let Value::Object(writer) = runtime.acquire_writable_writer(stream, prototype)?
            else { unreachable!() };
            Ok(writer)
        })
    }

    pub(super) fn pipe_destination_can_drain(&self, writer: usize) -> bool {
        let sink = self.sink(self.writer(writer).stream.unwrap());
        sink.state == State::Writable && sink.close.is_none()
    }

    pub(super) fn pipe_destination_accepts_abort(&self, writer: usize) -> bool {
        self.sink(self.writer(writer).stream.unwrap()).state == State::Writable
    }

    pub(super) fn pipe_destination_closed(&self, writer: usize) -> bool {
        let sink = self.sink(self.writer(writer).stream.unwrap());
        sink.state == State::Closed || sink.close.is_some()
    }

    pub(super) fn close_pipe_destination(&mut self, writer: usize, host: &mut dyn Host) -> Result<Value, Fault> {
        let stream = self.writer(writer).stream.unwrap();
        if self.pipe_destination_closed(writer) {
            return self.new_stream_reader_promise(true).map(Value::Object);
        }
        if self.sink(stream).state == State::Errored {
            return self.writable_rejected(stream);
        }
        self.writable_close(stream, host)
    }

    pub(super) fn detach_stream_pipe_writer(&mut self, id: usize) {
        let mut writer = self.writer(id);
        let Some(stream) = writer.stream.take() else { return };
        if self.sink(stream).writer == Some(id) {
            self.sink_mut(stream).writer = None;
        }
        *self.writer_mut(id) = writer;
        self.retire_abandoned_stream_promise(writer.ready);
        self.retire_abandoned_stream_promise(writer.closed);
    }

    fn acquire_writable_writer(
        &mut self, stream: usize, prototype: Option<Ordinary>,
    ) -> Result<Value, Fault> {
        let sink = self.sink(stream);
        if sink.writer.is_some() {
            return Err(type_error("WritableStream is already locked."));
        }
        let state = sink.state;
        let backpressure = sink.backpressure && sink.close.is_none();
        let failure = sink.failure.clone();
        let writer = self.prepare_stream_iteration(|runtime| {
            let ready = runtime.new_stream_reader_promise(
                state == State::Closed || (state == State::Writable && !backpressure),
            )?;
            let closed = runtime.new_stream_reader_promise(state == State::Closed)?;
            if let Some(failure) = failure {
                runtime.reject_writable_request(ready, &failure, true)?;
                if state == State::Errored {
                    runtime.reject_writable_request(closed, &failure, true)?;
                }
            }
            runtime.new_writable_handle(Handle::Writer(Writer {
                stream: Some(stream), ready, closed,
            }), prototype)
        })?;
        self.sink_mut(stream).writer = Some(writer);
        Ok(Value::Object(writer))
    }

    fn reject_writable_request(
        &mut self, promise: usize, failure: &Failure, handled: bool,
    ) -> Result<(), Fault> {
        let reason = self.copy_value(&failure.reason)?;
        if handled {
            self.mark_stream_closed_handled(promise);
        }
        self.reject_stream_promise(promise, reason, failure.visibility)
    }

    fn writable_rejected(&mut self, stream: usize) -> Result<Value, Fault> {
        let failure = self.sink(stream).failure.clone().expect("erroring writable stream has a reason");
        self.prepare_stream_iteration(|runtime| {
            let promise = runtime.new_stream_reader_promise(false)?;
            runtime.reject_writable_request(promise, &failure, false)?;
            Ok(Value::Object(promise))
        })
    }

    fn release_writable_writer(&mut self, id: usize, writer: Writer) -> Result<Value, Fault> {
        let Some(stream) = writer.stream else { return Ok(Value::Undefined) };
        let realm = self.objects[id].realm;
        let ((ready, closed), failure) = self.with_intrinsic_realm(realm, |runtime| {
            runtime.prepare_stream_iteration(|runtime| {
                runtime.with_promise_exception(type_error("WritableStream writer lock was released."), |runtime, reason| {
                    let failure = Failure { reason, visibility: runtime.stream_rejection_source() };
                    let mut ready = writer.ready;
                    let mut closed = writer.closed;
                    if !runtime.stream_promise_pending(ready) {
                        ready = runtime.new_stream_reader_promise(false)?;
                        runtime.reject_writable_request(ready, &failure, true)?;
                    }
                    if !runtime.stream_promise_pending(closed) {
                        closed = runtime.new_stream_reader_promise(false)?;
                        runtime.reject_writable_request(closed, &failure, true)?;
                    }
                    Ok(((ready, closed), failure))
                })
            })
        })?;
        self.sink_mut(stream).writer = None;
        *self.writer_mut(id) = Writer { stream: None, ready, closed };
        for promise in [writer.ready, writer.closed] {
            if self.stream_promise_pending(promise) {
                let result = self.reject_writable_request(promise, &failure, true);
                if result.is_err() {
                    self.retire_abandoned_stream_promise(writer.ready);
                    self.retire_abandoned_stream_promise(writer.closed);
                }
                result?;
            }
        }
        Ok(Value::Undefined)
    }

    fn allocate_writable_ready(&mut self, writer: usize) -> Result<usize, Fault> {
        let realm = self.objects[writer].realm;
        self.with_intrinsic_realm(realm, |runtime| runtime.new_stream_reader_promise(false))
    }

    fn queue_writable_chunk(
        &mut self, stream: usize, chunk: &Value, size: f64,
    ) -> Result<usize, Fault> {
        let chunk = self.copy_value(chunk)?;
        self.prepare_stream_iteration(|runtime| {
            let request = runtime.new_stream_reader_promise(false)?;
            let sink = runtime.sink(stream);
            let write_bytes = chunk.bytes();
            let available = runtime.limits.heap.retained_values.checked_sub(runtime.value_bytes)
                .and_then(|available| available.checked_sub(write_bytes))
                .ok_or_else(|| Fault::new("WritableStream queue retention limit reached."))?;
            let growth = limits::prepare_retained_growth(&sink.queue, 1, available)?;
            runtime.work(if growth.added == 0 { 1 } else { sink.queue.len().saturating_add(1) })?;
            let sink = runtime.sink(stream);
            let size_after = sink.queue_size + size;
            let backpressure = sink.high_water_mark - size_after <= 0.0;
            let new_ready = if backpressure && !sink.backpressure {
                sink.writer.map(|writer| runtime.allocate_writable_ready(writer).map(|ready| (writer, ready))).transpose()?
            } else {
                None
            };
            runtime.fetch_body_room(growth.added + write_bytes)?;
            runtime.value_bytes += growth.added + write_bytes;
            let sink = runtime.sink_mut(stream);
            growth.commit(&mut sink.queue);
            sink.queue_size = size_after;
            sink.queue_payload += write_bytes;
            sink.backpressure = backpressure;
            sink.queue.push(Write { request, chunk, size });
            if let Some((writer, ready)) = new_ready {
                runtime.writer_mut(writer).ready = ready;
            }
            Ok(request)
        })
    }

    pub(super) fn stream_pipe_write(
        &mut self, pipe: usize, writer: usize, chunk: &Value, host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let stream = self.writer(writer).stream.unwrap();
        self.write_writable_stream(writer, stream, chunk, Some(pipe), host)
    }

    fn writable_write(
        &mut self, writer: usize, stream: usize, chunk: &Value, host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        self.write_writable_stream(writer, stream, chunk, None, host)
    }

    fn write_writable_stream(
        &mut self, writer: usize, stream: usize, chunk: &Value, pipe: Option<usize>, host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let size_callback = self.sink(stream).algorithms.as_ref().and_then(|sink| sink.size);
        let size = if let Some(callback) = size_callback {
            let chunk = self.copy_value(chunk)?;
            self.call_value(Value::Function(callback), &[chunk], Value::Undefined, host)
                .and_then(|size| self.primitive_with_hint(size, false, host))
                .and_then(|size| { self.work(size.bytes())?; size.script_number() })
        } else {
            Ok(1.0)
        };
        if let Some(pipe) = pipe {
            if !self.validate_stream_pipe_work(pipe, host)? {
                return Ok(Value::Undefined);
            }
        }
        let size = match size {
            Ok(size) => size,
            Err(fault) => {
                self.writable_exception(stream, fault, host)?;
                1.0
            }
        };
        if self.writer(writer).stream != Some(stream) {
            return self.rejected_native_operation(type_error("WritableStream writer lock was released."));
        }
        let sink = self.sink(stream);
        if sink.state == State::Errored {
            return self.writable_rejected(stream);
        }
        if sink.close.is_some() || sink.state == State::Closed {
            return self.rejected_native_operation(type_error("WritableStream is closing or closed."));
        }
        if sink.state == State::Erroring {
            return self.writable_rejected(stream);
        }
        if !size.is_finite() || size < 0.0 {
            self.writable_exception(
                stream, Fault::exception("RangeError", "WritableStream chunk size must be finite and nonnegative."), host,
            )?;
            return self.writable_rejected(stream);
        }
        let request = self.queue_writable_chunk(stream, chunk, size)?;
        let outcome = self.advance_writable_sink(stream, host);
        self.writable_operation_result(stream, request, outcome)
    }

    fn writable_close(&mut self, stream: usize, host: &mut dyn Host) -> Result<Value, Fault> {
        let sink = self.sink(stream);
        if sink.close.is_some() || matches!(sink.state, State::Closed | State::Errored) {
            return self.rejected_native_operation(type_error("WritableStream cannot close again."));
        }
        let request = self.new_stream_reader_promise(false)?;
        self.sink_mut(stream).close = Some(request);
        let outcome = (|| {
            if let Some(writer) = self.sink_writer(stream) {
                if self.sink(stream).state == State::Writable {
                    self.promise_settle(writer.ready, Value::Undefined, false)?;
                }
            }
            self.advance_writable_sink(stream, host)
        })();
        self.writable_operation_result(stream, request, outcome)
    }

    pub(super) fn stream_pipe_abort(
        &mut self, pipe: usize, writer: usize, value: &Value, host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let stream = self.writer(writer).stream.unwrap();
        self.abort_writable_stream(stream, value, Some(pipe), host)
    }

    fn writable_abort(&mut self, stream: usize, value: &Value, host: &mut dyn Host) -> Result<Value, Fault> {
        self.abort_writable_stream(stream, value, None, host)
    }

    fn abort_writable_stream(
        &mut self, stream: usize, value: &Value, pipe: Option<usize>, host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let sink = self.sink(stream);
        if matches!(sink.state, State::Closed | State::Errored) {
            return self.new_stream_reader_promise(true).map(Value::Object);
        }
        let Some(Handle::Controller(controller)) = self.writable_handle(sink.controller)
        else { unreachable!() };
        if let Some((controller, _)) = controller.abort {
            self.abort_native_operation(controller, abort_interface::ABORT, std::slice::from_ref(value), host)
                .expect("abort is a native dispatch operation")?;
            if let Some(pipe) = pipe {
                if !self.validate_stream_pipe_work(pipe, host)? {
                    return Ok(Value::Undefined);
                }
            }
        }
        let sink = self.sink(stream);
        if matches!(sink.state, State::Closed | State::Errored) {
            return self.new_stream_reader_promise(true).map(Value::Object);
        }
        if let Some(abort) = &sink.abort {
            return Ok(Value::Object(abort.request));
        }
        let already_erroring = sink.state == State::Erroring;
        let reason = if already_erroring { Value::Undefined } else { self.copy_value(value)? };
        let failure = Failure { reason: reason.clone(), visibility: self.stream_rejection_source() };
        let request = self.prepare_stream_iteration(|runtime| {
            let request = runtime.new_stream_reader_promise(false)?;
            runtime.fetch_body_room(reason.bytes())?;
            runtime.value_bytes += reason.bytes();
            runtime.sink_mut(stream).abort = Some(Abort { request, reason, already_erroring });
            Ok(request)
        })?;
        // The signal listeners have returned before the request exists. A
        // sink abort algorithm runs only after the stream becomes Errored,
        // when reentrant abort resolves without returning this request.
        let outcome = if already_erroring {
            Ok(())
        } else {
            self.start_writable_error(stream, failure, false, host)
        };
        self.writable_operation_result(stream, request, outcome)
    }

    fn writable_operation_result(
        &mut self, stream: usize, request: usize, outcome: Result<(), Fault>,
    ) -> Result<Value, Fault> {
        if let Err(fault) = outcome {
            self.retire_writable_sink_now(stream, Some(request));
            self.reclaim_unexposed_stream_promise(request);
            return Err(fault);
        }
        Ok(Value::Object(request))
    }

    pub(super) fn writable_stream_builtin(
        &mut self, operation: Op, args: &[Value], this: Value, host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let marker = self.transient_marker();
        let outcome = match operation {
            Op::Transform(op) => self.transform_stream_operation(op, args, this, host),
            _ => self.writable_stream_operation(operation, args, this, host),
        };
        self.restore_transient_marker(marker);
        outcome
    }

    fn writable_stream_operation(
        &mut self, operation: Op, args: &[Value], this: Value, host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let rejected = matches!(operation, Op::Write | Op::AbortStream | Op::AbortWriter | Op::CloseStream | Op::CloseWriter | Op::Ready | Op::Closed);
        let value = args.first().unwrap_or(&Value::Undefined);
        let Value::Object(id) = this else {
            let error = type_error("Writable stream operation has an incompatible receiver.");
            return if rejected { self.rejected_native_operation(error) } else { Err(error) };
        };
        match (operation, self.writable_handle(id)) {
            (Op::Locked, Some(Handle::Sink(sink))) => Ok(Value::Bool(sink.writer.is_some())),
            (Op::GetWriter, Some(Handle::Sink(_))) => {
                self.acquire_writable_writer(id, self.writable_stream_roots.writer.map(Ordinary::Object))
            }
            (Op::AbortStream | Op::CloseStream, Some(Handle::Sink(sink))) => {
                if sink.writer.is_some() {
                    self.rejected_native_operation(type_error("WritableStream is locked."))
                } else if matches!(operation, Op::AbortStream) {
                    self.writable_abort(id, value, host)
                } else {
                    self.writable_close(id, host)
                }
            }
            (Op::Ready, Some(Handle::Writer(writer))) => Ok(Value::Object(writer.ready)),
            (Op::Closed, Some(Handle::Writer(writer))) => Ok(Value::Object(writer.closed)),
            (Op::DesiredSize, Some(Handle::Writer(writer))) => {
                let stream = writer.stream.ok_or_else(|| type_error("WritableStream writer lock was released."))?;
                Ok(self.sink(stream).desired_size())
            }
            (Op::ReleaseLock, Some(Handle::Writer(writer))) => self.release_writable_writer(id, *writer),
            (Op::Write | Op::AbortWriter | Op::CloseWriter, Some(Handle::Writer(writer))) => {
                let Some(stream) = writer.stream else {
                    return self.rejected_native_operation(type_error("WritableStream writer lock was released."));
                };
                match operation {
                    Op::Write => self.writable_write(id, stream, value, host),
                    Op::AbortWriter => self.writable_abort(stream, value, host),
                    Op::CloseWriter => self.writable_close(stream, host),
                    _ => unreachable!(),
                }
            }
            (Op::Signal, Some(Handle::Controller(controller))) => {
                Ok(controller.abort.map_or(Value::Undefined, |(_, signal)| Value::Host(signal)))
            }
            (Op::Error, Some(Handle::Controller(controller))) => {
                let stream = controller.stream;
                if self.sink(stream).state == State::Writable {
                    let failure = Failure {
                        reason: self.copy_value(value)?,
                        visibility: self.stream_rejection_source(),
                    };
                    self.start_writable_error(stream, failure, true, host)?;
                }
                Ok(Value::Undefined)
            }
            (Op::Stream | Op::Writer | Op::Controller, _) => Err(type_error("Writable stream constructor requires new.")),
            _ => {
                let error = type_error("Writable stream operation has an incompatible receiver.");
                if rejected { self.rejected_native_operation(error) } else { Err(error) }
            }
        }
    }
}

impl Runtime {
    fn clear_writable_algorithms(&mut self, stream: usize) {
        if let Some(algorithms) = self.sink_mut(stream).algorithms.take() {
            self.value_bytes -= algorithms.receiver.bytes();
        }
    }

    fn start_writable_error(
        &mut self, stream: usize, failure: Failure, clear_algorithms: bool, host: &mut dyn Host,
    ) -> Result<(), Fault> {
        if self.sink(stream).state != State::Writable {
            return Ok(());
        }
        let bytes = failure.reason.bytes();
        self.work(bytes)?;
        self.fetch_body_room(bytes)?;
        let writer = self.sink(stream).writer;
        let replacement = if let Some(writer) = writer {
            if self.stream_promise_pending(self.writer(writer).ready) {
                None
            } else {
                let realm = self.objects[writer].realm;
                let ready = self.with_intrinsic_realm(realm, |runtime| {
                    runtime.prepare_stream_iteration(|runtime| {
                        let ready = runtime.new_stream_reader_promise(false)?;
                        runtime.reject_writable_request(ready, &failure, true)?;
                        runtime.fetch_body_room(bytes)?;
                        Ok(ready)
                    })
                })?;
                Some((writer, ready))
            }
        } else {
            None
        };
        self.value_bytes += bytes;
        let sink = self.sink_mut(stream);
        sink.state = State::Erroring;
        sink.failure = Some(failure.clone());
        if clear_algorithms {
            self.clear_writable_algorithms(stream);
        }
        if let Some((writer, ready)) = replacement {
            self.writer_mut(writer).ready = ready;
        } else if let Some(writer) = writer {
            self.reject_writable_request(self.writer(writer).ready, &failure, true)?;
        }
        self.advance_writable_sink(stream, host)
    }

    fn writable_exception(&mut self, stream: usize, fault: Fault, host: &mut dyn Host) -> Result<(), Fault> {
        let visibility = fault.classic_visibility.unwrap_or_else(|| self.stream_rejection_source());
        self.with_promise_exception(fault, |runtime, reason| {
            if runtime.sink(stream).state == State::Writable {
                let failure = Failure { reason, visibility };
                runtime.start_writable_error(stream, failure, true, host)?;
            }
            Ok(())
        })
    }

    fn settle_writable_request(&mut self, request: usize, failure: Option<&Failure>) -> Result<(), Fault> {
        if let Some(failure) = failure {
            return self.reject_writable_request(request, failure, false);
        }
        self.promise_settle(request, Value::Undefined, false)
    }

    fn invoke_writable_sink(
        &mut self, stream: usize, step: Step, callback: Option<usize>,
        args: &[Value], host: &mut dyn Host,
    ) -> Result<(), Fault> {
        let transform = self.sink(stream).transform;
        let receiver = if callback.is_some() {
            let algorithms = self.sink(stream).algorithms.as_ref().unwrap();
            let receiver = algorithms.receiver.clone();
            self.copy_value(&receiver)?
        } else {
            Value::Undefined
        };
        self.sink_mut(stream).in_flight = Some(step);
        let outcome = if let Some(callback) = callback {
            self.call_value(Value::Function(callback), args, receiver, host)
        } else {
            Ok(Value::Undefined)
        };
        if transform.is_some_and(|id| !self.active_transform(id, host)) {
            return Ok(());
        }
        if matches!(step, Step::Close | Step::Abort) {
            self.clear_writable_algorithms(stream);
        }
        let outcome = self.stream_callback_promise(outcome, host)?;
        self.observe_writable_sink(outcome, stream, step)
    }

    fn advance_writable_sink(&mut self, stream: usize, host: &mut dyn Host) -> Result<(), Fault> {
        let sink = self.sink(stream);
        if !sink.started || sink.in_flight.is_some() {
            return Ok(());
        }
        if sink.state == State::Erroring {
            return self.finish_writable_error(stream, host);
        }
        if sink.state != State::Writable {
            return Ok(());
        }
        if let Some(write) = sink.queue.first() {
            if sink.transform
                .is_some_and(|id| !self.transform_write_has_demand(id)) {
                return Ok(());
            }
            let callback = sink.algorithms.as_ref().and_then(|algorithms| algorithms.write);
            let controller = sink.controller;
            let chunk = write.chunk.clone();
            let chunk = self.copy_value(&chunk)?;
            return self.invoke_writable_sink(stream, Step::Write, callback, &[chunk, Value::Object(controller)], host);
        }
        if sink.close.is_some() {
            let callback = sink.algorithms.as_ref().and_then(|algorithms| algorithms.close);
            return self.invoke_writable_sink(stream, Step::Close, callback, &[], host);
        }
        Ok(())
    }

    fn finish_writable_error(&mut self, stream: usize, host: &mut dyn Host) -> Result<(), Fault> {
        let sink = self.sink_mut(stream);
        sink.state = State::Errored;
        let failure = sink.failure.clone().unwrap();
        let writes = std::mem::take(&mut sink.queue);
        let bytes = writes.capacity() * size_of::<Write>() + std::mem::take(&mut sink.queue_payload);
        sink.queue_size = 0.0;
        let settled = writes.iter().try_for_each(|write| self.reject_writable_request(write.request, &failure, false));
        if settled.is_err() {
            for write in &writes {
                self.retire_abandoned_stream_promise(write.request);
            }
        }
        self.value_bytes -= bytes;
        settled?;
        let sink = self.sink(stream);
        match &sink.abort {
            Some(abort) if abort.already_erroring => {
                self.settle_writable_request(abort.request, Some(&failure))?;
                self.clear_writable_abort(stream);
                self.clear_writable_algorithms(stream);
                self.reject_writable_close_and_closed(stream, &failure)
            }
            Some(abort) => {
                let callback = sink.algorithms.as_ref().and_then(|algorithms| algorithms.abort);
                let reason = abort.reason.clone();
                let reason = self.copy_value(&reason)?;
                self.invoke_writable_sink(stream, Step::Abort, callback, &[reason], host)
            }
            None => {
                self.clear_writable_algorithms(stream);
                self.reject_writable_close_and_closed(stream, &failure)
            }
        }
    }

    fn clear_writable_abort(&mut self, stream: usize) {
        if let Some(abort) = self.sink_mut(stream).abort.take() {
            self.value_bytes -= abort.reason.bytes();
        }
    }

    fn reject_writable_close_and_closed(&mut self, stream: usize, failure: &Failure) -> Result<(), Fault> {
        if let Some(request) = self.sink(stream).close {
            self.reject_writable_request(request, failure, false)?;
            self.sink_mut(stream).close = None;
        }
        if let Some(writer) = self.sink_writer(stream) {
            self.reject_writable_request(writer.closed, failure, true)?;
        }
        Ok(())
    }

    fn complete_writable_write(
        &mut self, stream: usize, failure: Option<Failure>, host: &mut dyn Host,
    ) -> Result<(), Fault> {
        let request = self.sink(stream).queue[0].request;
        self.work(self.sink(stream).queue.len())?;
        self.settle_writable_request(request, failure.as_ref())?;
        let sink = self.sink_mut(stream);
        let write = sink.queue.remove(0);
        sink.queue_size = if sink.queue.is_empty() { 0.0 } else { (sink.queue_size - write.size).max(0.0) };
        let bytes = write.chunk.bytes();
        sink.queue_payload -= bytes;
        self.value_bytes -= bytes;
        if let Some(failure) = failure {
            if self.sink(stream).state == State::Writable {
                self.sink_mut(stream).in_flight = None;
                return self.start_writable_error(stream, failure, true, host);
            }
        } else {
            let sink = self.sink(stream);
            if sink.close.is_none() && sink.state == State::Writable
                && sink.backpressure && sink.high_water_mark - sink.queue_size > 0.0
            {
                self.sink_mut(stream).backpressure = false;
                if let Some(writer) = self.sink_writer(stream) {
                    self.promise_settle(writer.ready, Value::Undefined, false)?;
                }
            }
        }
        self.sink_mut(stream).in_flight = None;
        self.advance_writable_sink(stream, host)
    }

    fn complete_writable_close(
        &mut self, stream: usize, failure: Option<Failure>, host: &mut dyn Host,
    ) -> Result<(), Fault> {
        let sink = self.sink(stream);
        let request = sink.close.unwrap();
        let abort = sink.abort.as_ref().map(|abort| abort.request);
        self.settle_writable_request(request, failure.as_ref())?;
        self.sink_mut(stream).close = None;
        if let Some(abort) = abort {
            self.settle_writable_request(abort, failure.as_ref())?;
            self.clear_writable_abort(stream);
        }
        if let Some(failure) = failure {
            self.sink_mut(stream).in_flight = None;
            if self.sink(stream).state == State::Writable {
                return self.start_writable_error(stream, failure, false, host);
            }
            return self.advance_writable_sink(stream, host);
        }
        if let Some(writer) = self.sink_writer(stream) {
            self.promise_settle(writer.closed, Value::Undefined, false)?;
        }
        let sink = self.sink_mut(stream);
        sink.state = State::Closed;
        sink.in_flight = None;
        let queue_capacity = std::mem::take(&mut sink.queue).capacity() * size_of::<Write>();
        let failure_bytes = sink.failure.take().map_or(0, |failure| failure.reason.bytes());
        self.value_bytes -= queue_capacity + failure_bytes;
        Ok(())
    }

    pub(super) fn continue_writable_sink(
        &mut self, stream: usize, step: Step, rejection: Option<(Value, ClassicErrorVisibility)>,
        host: &mut dyn Host,
    ) -> Result<(), Fault> {
        if self.sink(stream).transform.is_some_and(|id| !self.active_transform(id, host)) {
            return Ok(());
        }
        let failure = rejection.map(|(reason, visibility)| Failure { reason, visibility });
        let outcome = self.complete_writable_step(stream, step, failure, host);
        if outcome.is_err() {
            // The callback has completed and its settlement cannot be retried.
            self.retire_writable_sink_now(stream, None);
        }
        outcome
    }

    fn complete_writable_step(
        &mut self, stream: usize, step: Step, failure: Option<Failure>, host: &mut dyn Host,
    ) -> Result<(), Fault> {
        if step == Step::Start {
            let sink = self.sink_mut(stream);
            if sink.started {
                return Ok(());
            }
            sink.started = true;
            if let Some(failure) = failure {
                if self.sink(stream).state == State::Writable {
                    return self.start_writable_error(stream, failure, true, host);
                }
            }
            return self.advance_writable_sink(stream, host);
        }
        if self.sink(stream).in_flight != Some(step) {
            return Ok(());
        }
        match step {
            Step::Write => self.complete_writable_write(stream, failure, host),
            Step::Close => self.complete_writable_close(stream, failure, host),
            Step::Abort => {
                let request = self.sink(stream).abort.as_ref().unwrap().request;
                self.settle_writable_request(request, failure.as_ref())?;
                let failure = self.sink(stream).failure.clone().unwrap();
                self.reject_writable_close_and_closed(stream, &failure)?;
                self.clear_writable_abort(stream);
                self.sink_mut(stream).in_flight = None;
                Ok(())
            }
            Step::Start => unreachable!(),
        }
    }

    pub(super) fn retire_writable_sink(&mut self, stream: usize) {
        let Some(Handle::Sink(sink)) = self.writable_handle(stream) else { return };
        let writer = self.sink_writer(stream);
        let terminal_pending = sink.state == State::Errored
            && writer.is_some_and(|writer| self.stream_promise_pending(writer.closed));
        if sink.state == State::Closed || (!terminal_pending && sink.started && sink.in_flight.is_none()
            && sink.queue.is_empty() && sink.close.is_none() && sink.abort.is_none()
            && sink.state != State::Erroring)
        {
            return;
        }
        self.retire_writable_sink_now(stream, None);
    }

    fn retire_writable_sink_now(&mut self, stream: usize, unexposed: Option<usize>) {
        let writer = self.sink_writer(stream);
        self.clear_writable_algorithms(stream);
        let sink = self.sink_mut(stream);
        let writes = std::mem::take(&mut sink.queue);
        let close = sink.close.take();
        let abort = sink.abort.take();
        let bytes = writes.capacity() * size_of::<Write>() + std::mem::take(&mut sink.queue_payload);
        sink.queue_size = 0.0;
        sink.started = true;
        sink.in_flight = None;
        sink.state = State::Errored;
        sink.failure.get_or_insert(Failure {
            reason: Value::Undefined, visibility: ClassicErrorVisibility::Muted,
        });
        self.value_bytes -= bytes;
        for write in writes {
            if Some(write.request) != unexposed {
                self.retire_abandoned_stream_promise(write.request);
            }
        }
        if let Some(abort) = abort {
            self.value_bytes -= abort.reason.bytes();
            if Some(abort.request) != unexposed {
                self.retire_abandoned_stream_promise(abort.request);
            }
        }
        if let Some(close) = close.filter(|request| Some(*request) != unexposed) {
            self.retire_abandoned_stream_promise(close);
        }
        if let Some(writer) = writer {
            self.retire_abandoned_stream_promise(writer.ready);
            self.retire_abandoned_stream_promise(writer.closed);
        }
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

    fn run(runtime: &mut Runtime, script: &str) {
        runtime.begin_job();
        runtime.execute(script, &mut NoHost).unwrap();
        let diagnostics = runtime.microtask_checkpoint(&mut NoHost).unwrap();
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
    }

    #[test]
    fn writable_stream_orders_sink_and_preserves_ready_backpressure() {
        let mut runtime = Runtime::for_test();
        run(&mut runtime, r#"
            var open, finishFirst, controller, events=[], ready=false;
            var sink={
                start(c){controller=c;return new Promise(function(resolve){open=resolve;});},
                write(chunk,c){
                    if(this!==sink||c!==controller)throw 'write receiver';
                    events.push('write:'+chunk);
                    if(chunk==='a')return new Promise(function(resolve){finishFirst=resolve;});
                },
                close(){if(this!==sink)throw 'close receiver';events.push('close');}
            };
            var stream=new WritableStream(sink), writer=stream.getWriter();
            if(!stream.locked||!(writer instanceof WritableStreamDefaultWriter)||
               !(controller instanceof WritableStreamDefaultController)||writer.desiredSize!==1)
                throw 'stream interfaces';
            var initial=writer.ready;
            writer.write('a').then(function(){events.push('a done');});
            if(initial===writer.ready||writer.desiredSize!==0)throw 'ready was not replaced';
            writer.ready.then(function(){ready=true;});
            writer.write('b').then(function(){events.push('b done');});
            if(writer.desiredSize!==-1||events.length||ready)throw 'start gate and queue size';
        "#);
        run(&mut runtime, "open();");
        run(&mut runtime, "if(events.join(',')!=='write:a'||ready)throw 'parallel sink write';finishFirst();");
        run(&mut runtime, r#"
            if(events.join(',')!=='write:a,write:b,a done,b done'||!ready||writer.desiredSize!==1)
                throw 'completion order or backpressure';
            writer.closed.then(function(){events.push('closed');});
            writer.close().then(function(){events.push('close done');});
        "#);
        run(&mut runtime, r#"
            if(events.join(',')!=='write:a,write:b,a done,b done,close,close done,closed'||writer.desiredSize!==0)
                throw 'close ordering';
            writer.releaseLock();
            var next=new WritableStreamDefaultWriter(stream);
            if(next.desiredSize!==0||!stream.locked)throw 'closed stream writer';
        "#);
    }

    #[test]
    fn writable_stream_abort_waits_for_inflight_write_and_for_sink_abort() {
        let mut runtime = Runtime::for_test();
        run(&mut runtime, r#"
            var finishWrite, finishAbort, reason={}, abortReason, rejected, closed, saved=[], done=0;
            var stream=new WritableStream({
                write(chunk){
                    saved.push(chunk);
                    return new Promise(function(resolve){finishWrite=resolve;});
                },
                abort(value){
                    abortReason=value;
                    return new Promise(function(resolve){finishAbort=resolve;});
                }
            }), writer=stream.getWriter();
        "#);
        run(&mut runtime, r#"
            writer.closed.catch(function(value){closed=value;});
            writer.write('first').then(function(){done++;});
            writer.write('second').catch(function(value){rejected=value;});
            var abort=writer.abort(reason);
            if(abort!==writer.abort('other')||abortReason||writer.desiredSize!==null)throw 'abort not pending';
            abort.then(function(){done++;});
            finishWrite();
        "#);
        run(&mut runtime, r#"
            if(done!==1||saved.join(',')!=='first'||abortReason!==reason||
               rejected!==reason||closed!==undefined)throw 'abort or pending write order';
            finishAbort('ignored');
        "#);
        run(&mut runtime, "if(done!==2||closed!==reason)throw 'sink abort did not finish';");
    }

    #[test]
    fn writable_stream_size_can_release_lock_and_next_writer_recovers() {
        let mut runtime = Runtime::for_test();
        run(&mut runtime, r#"
            var release=true, error, chunks=[], rready, rclosed, t={};
            var stream=new WritableStream({write(v){chunks.push(v);}},{
                size(v){if(release)writer.releaseLock();return 1;}
            }), writer=stream.getWriter();
            writer.closed.catch(function(e){rclosed=e;});
            writer.write(t).catch(function(e){error=e;});
            writer.ready.catch(function(e){rready=e;});
        "#);
        run(&mut runtime, r#"
            if(chunks.length||stream.locked||rclosed!==rready||rready.name!=='TypeError'||error.name!=='TypeError')
                throw 'write crossed released writer';
            release=false;
            var next=stream.getWriter();
            next.write(t);
        "#);
        run(&mut runtime, "if(chunks.length!==1||chunks[0]!==t)throw 'replacement lost stream';");
    }

    #[test]
    fn writable_stream_preserves_muted_strategy_fault_through_reportable_write() {
        let mut runtime = Runtime::for_test();
        runtime.begin_job();
        runtime.execute_owned_classic(r#"
            var secret={value:'private'};
            var stream=new WritableStream({}, {size(){throw secret;}}), writer=stream.getWriter();
        "#, ClassicErrorVisibility::Muted, None, &mut NoHost).unwrap();
        assert!(runtime.microtask_checkpoint(&mut NoHost).unwrap().is_empty());
        runtime.active_classic_source = Some(ClassicErrorVisibility::Report);
        runtime.begin_job();
        runtime.execute_owned_classic(r#"
            var seen;
            writer.write(1).catch(function(reason){seen=reason;});
            writer.write(2);
        "#, ClassicErrorVisibility::Report, None, &mut NoHost).unwrap();
        assert!(runtime.microtask_checkpoint(&mut NoHost).unwrap().is_empty());
        let Value::Object(stream) = runtime.binding_value(runtime.global_environment, "stream").unwrap()
        else { unreachable!() };
        assert!(matches!(runtime.sink(stream).failure.as_ref().unwrap().visibility, ClassicErrorVisibility::Muted));
        run(&mut runtime, "if(seen!==secret)throw 'lost explicit reason';");
    }

    #[test]
    fn writable_stream_preserves_sink_when_error_admission_refuses() {
        let mut runtime = Runtime::for_capacity_test();
        run(&mut runtime, r#"
            var calls=0;
            var stream=new WritableStream({write(){calls++;}}), writer=stream.getWriter();
        "#);
        let Value::Object(stream) = runtime.binding_value(runtime.global_environment, "stream").unwrap()
        else { unreachable!() };
        runtime.copy_bytes = 0;
        let failure = Failure { reason: Value::String("large".into()), visibility: ClassicErrorVisibility::Report };
        assert!(runtime.start_writable_error(stream, failure, true, &mut NoHost).is_err());
        runtime.cancel_microtasks();
        assert!(runtime.sink(stream).state == State::Writable);
        run(&mut runtime, "writer.write(1);");
        run(&mut runtime, "if(calls!==1)throw 'lost sink callback';");
    }

    #[test]
    fn writable_stream_retires_after_irreversible_rejection_admission_refuses() {
        let mut runtime = Runtime::for_capacity_test();
        run(&mut runtime, r#"
            var calls=0;
            var starting=new WritableStream({
                start(){return new Promise(function(){});}, write(){calls++;}
            }), startWriter=starting.getWriter();
            var writing=new WritableStream({write(){return new Promise(function(){});}});
            var writeWriter=writing.getWriter(), pending=writeWriter.write(1);
        "#);
        let Value::Object(starting) = runtime.binding_value(runtime.global_environment, "starting").unwrap()
        else { unreachable!() };
        let Value::Object(writing) = runtime.binding_value(runtime.global_environment, "writing").unwrap()
        else { unreachable!() };
        let failure = || Some((Value::String("refused stored reason".into()), ClassicErrorVisibility::DiagnosticOnly));
        for (stream, step, allowance) in [(starting, Step::Start, 0), (writing, Step::Write, 1)] {
            runtime.copy_bytes = allowance;
            assert!(runtime.continue_writable_sink(stream, step, failure(), &mut NoHost).is_err());
            assert!(runtime.sink(stream).state == State::Errored);
            assert!(runtime.sink(stream).in_flight.is_none());
            assert!(runtime.sink(stream).queue.is_empty());
            assert!(!runtime.stream_promise_pending(runtime.sink_writer(stream).unwrap().closed));
        }
        runtime.cancel_microtasks();
        run(&mut runtime, r#"
            pending.catch(function(){});
            startWriter.write(2).catch(function(){});
            writeWriter.write(2).catch(function(){});
            if(calls)throw 'failed sink ran again';
        "#);
    }

    #[test]
    fn writable_stream_reclaims_unpublished_requests_after_late_refusal() {
        let mut runtime = Runtime::for_capacity_test();
        run(&mut runtime, r#"
            var marker;
            var written=new WritableStream({write(){marker={saved:1};}}, {highWaterMark:2});
            var writer=written.getWriter(), closed=new WritableStream();
        "#);
        let Value::Object(written) = runtime.binding_value(runtime.global_environment, "written").unwrap()
        else { unreachable!() };
        let Value::Object(closed) = runtime.binding_value(runtime.global_environment, "closed").unwrap()
        else { unreachable!() };
        let writer = runtime.sink(written).writer.unwrap();
        let limits = runtime.limits.heap.objects;
        runtime.fill_object_slots(2);
        let first = runtime.objects.len();
        assert!(runtime.writable_write(writer, written, &Value::Number(1.0), &mut NoHost).is_err());
        assert!(runtime.sink(written).queue.is_empty());
        assert!(runtime.sink(written).state == State::Errored);
        assert_eq!(runtime.objects.len(), first + 2);
        assert!(runtime.objects.get(first).is_none(), "the request is freed");
        assert_eq!(runtime.free_objects.len(), 1);
        assert!(matches!(runtime.binding_value(runtime.global_environment, "marker").unwrap(), Value::Object(id) if id == first + 1));
        let before = (runtime.objects.len(), runtime.properties, runtime.value_bytes);
        // The freed slot has room for one object.
        runtime.limits.heap.objects = before.0;
        assert!(runtime.writable_close(closed, &mut NoHost).is_err());
        assert!(runtime.sink(closed).close.is_none());
        assert!(runtime.sink(closed).state == State::Errored);
        assert_eq!((runtime.objects.len(), runtime.properties, runtime.value_bytes), before);
        runtime.limits.heap.objects = limits;
        run(&mut runtime, "if(marker.saved!==1)throw 'lost reentrant allocation';");
    }

    #[test]
    fn native_transform_stream_retires_both_endpoints_on_cancel_stage_refusal() {
        let mut runtime = Runtime::for_capacity_test();
        run(&mut runtime, r#"
            var calls=0;
            var pair=new TransformStream({cancel(){calls++;}});
            var endpoint=pair.writable.getWriter(), request=endpoint.write(1);
        "#);
        let Value::Object(pair) = runtime.binding_value(runtime.global_environment, "pair").unwrap()
        else { unreachable!() };
        let Value::Object(request) = runtime.binding_value(runtime.global_environment, "request").unwrap()
        else { unreachable!() };
        let Value::Object(readable) = runtime.read_property(&Value::Object(pair), "readable", &mut NoHost).unwrap()
        else { unreachable!() };
        let Value::Object(writable) = runtime.read_property(&Value::Object(pair), "writable", &mut NoHost).unwrap()
        else { unreachable!() };
        let before = runtime.objects.len();
        let limit = runtime.limits.heap.objects;
        // Admit the outward cancellation Promise, then refuse the private finish Promise.
        runtime.limits.heap.objects = before + 1;
        assert!(runtime.fetch_body_stream_builtin(fetch_body_stream::Op::CancelStream,
            &[Value::Undefined], Value::Object(readable), &mut NoHost).is_err());
        runtime.limits.heap.objects = limit;
        assert_eq!(runtime.objects.len(), before + 1);
        assert!(!runtime.active_transform(pair, &NoHost));
        assert!(!runtime.stream_promise_pending(request));
        assert!(runtime.sink(writable).queue.is_empty());
        run(&mut runtime, "if(calls||endpoint.desiredSize!==null)throw 'cancel refusal left live work';");
    }

    #[test]
    fn writable_stream_refuses_write_before_queue_and_retires_held_work() {
        let mut runtime = Runtime::for_capacity_test();
        run(&mut runtime, r#"
            var open, observed=0;
            var stream=new WritableStream({
                start(){return new Promise(function(resolve){open=resolve;});},
                write(){observed++;}
            }), writer=stream.getWriter();
        "#);
        let Value::Object(stream) = runtime.binding_value(runtime.global_environment, "stream").unwrap()
        else { unreachable!() };
        let writer = runtime.sink(stream).writer.unwrap();
        let original = runtime.writer(writer);
        let limits = runtime.limits.heap.objects;
        let before = (runtime.objects.len(), runtime.properties, runtime.value_bytes);
        runtime.limits.heap.objects = before.0 + 1;
        assert!(runtime.writable_write(writer, stream, &Value::Number(1.0), &mut NoHost).is_err());
        assert_eq!((runtime.objects.len(), runtime.properties, runtime.value_bytes), before);
        assert_eq!(runtime.writer(writer).ready, original.ready);
        assert!(runtime.sink(stream).queue.is_empty());
        runtime.limits.heap.objects = limits;
        run(&mut runtime, "var pending=writer.write(2);pending.then(function(){observed++;});");
        let request = runtime.sink(stream).queue[0].request;
        runtime.cancel_microtasks();
        assert!(!runtime.stream_promise_pending(request));
        assert!(!runtime.stream_promise_pending(original.closed));
        run(&mut runtime, "open();if(observed||writer.desiredSize!==null)throw 'stale work';");
        run(&mut runtime, "if(observed)throw 'retired callback ran';");
    }
}
