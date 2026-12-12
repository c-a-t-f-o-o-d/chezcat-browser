//! Native TransformStream joining a default source and sink.
//! https://streams.spec.whatwg.org/#ts
use super::*;
use std::mem::size_of;
use std::sync::{Arc, atomic::{AtomicBool, Ordering}};

const STREAM: &str = "TransformStream";
const CONTROLLER: &str = "TransformStreamDefaultController";

#[derive(Clone, Copy)]
pub(in super::super) enum Op {
    Constructor,
    Controller,
    Readable,
    Writable,
    DesiredSize,
    Enqueue,
    Error,
    Terminate,
    Pull,
    Write,
    Flush,
    Abort,
}

impl Op {
    pub(super) fn arity(self) -> usize {
        usize::from(matches!(self, Self::Enqueue | Self::Error))
    }
}

#[derive(Clone, Copy)]
pub(in super::super) enum Stage {
    Write,
    Flush,
    Cancel,
    Abort,
}

struct Finish {
    promise: usize,
    reason: Option<Failure>,
}

pub(super) struct Data {
    pub(super) receiver: Value,
    controller: usize,
    readable: usize,
    writable: usize,
    transform: Option<usize>,
    flush: Option<usize>,
    cancel: Option<usize>,
    window: Option<u32>,
    document_connected: Option<Arc<AtomicBool>>,
    finish: Option<Finish>,
    start_observed: Option<usize>,
    write_observed: Option<(usize, usize)>,
    finish_observed: Option<(usize, usize)>,
    cancel_request: Option<usize>,
    pending_assimilations: Option<usize>,
    child_index: Option<usize>,
    retired: bool,
}

impl Data {
    pub(super) fn reachability_edges(&self, add: &mut impl FnMut(Edge)) {
        for object in [self.controller, self.readable, self.writable] {
            add(Edge::Object(object));
        }
        Edge::value(&self.receiver, add);
        if let Some(finish) = &self.finish {
            add(Edge::Object(finish.promise));
            if let Some(reason) = &finish.reason {
                Edge::value(&reason.reason, add);
            }
        }
        for object in self.start_observed.into_iter()
            .chain(self.write_observed.into_iter().flat_map(|(promise, output)| [promise, output]))
            .chain(self.finish_observed.into_iter().map(|(promise, _)| promise))
            .chain(self.cancel_request)
            .chain(self.pending_assimilations)
        {
            add(Edge::Object(object));
        }
        for function in [self.transform, self.flush, self.cancel].into_iter().flatten() {
            add(Edge::Function(function));
        }
    }
}

impl Runtime {
    pub(super) fn initialize_transform_streams(&mut self) -> Result<(), Fault> {
        let stream = self.initialize_writable_interface(STREAM, super::Op::Transform(Op::Constructor), &[
            ("readable", super::Op::Transform(Op::Readable), true),
            ("writable", super::Op::Transform(Op::Writable), true),
        ])?;
        let controller = self.initialize_writable_interface(CONTROLLER, super::Op::Transform(Op::Controller), &[
            ("desiredSize", super::Op::Transform(Op::DesiredSize), true),
            ("enqueue", super::Op::Transform(Op::Enqueue), false),
            ("error", super::Op::Transform(Op::Error), false),
            ("terminate", super::Op::Transform(Op::Terminate), false),
        ])?;
        self.writable_stream_roots.transform = Some(stream);
        self.writable_stream_roots.transform_controller = Some(controller);
        Ok(())
    }

    fn transform_data(&self, id: usize) -> &Data {
        let Some(Handle::Transform(data)) = self.writable_handle(id) else { unreachable!() };
        data
    }

    fn transform_data_mut(&mut self, id: usize) -> &mut Data {
        let Handle::Transform(data) = &mut self.objects[id].writable_stream.as_mut().unwrap().0
        else { unreachable!() };
        data
    }

    pub(in super::super) fn pending_transform_assimilations(&mut self, id: usize) -> &mut Option<usize> {
        &mut self.transform_data_mut(id).pending_assimilations
    }

    pub(in super::super) fn transform_stream_inactive(&self, id: usize) -> bool {
        let data = self.transform_data(id);
        data.retired || data.document_connected.as_ref()
            .is_some_and(|connected| !connected.load(Ordering::Acquire))
    }

    fn convert_transform_strategy(
        &mut self, value: &Value, default_mark: f64, host: &mut dyn Host,
    ) -> Result<(f64, Option<usize>), Fault> {
        if matches!(value, Value::Undefined | Value::Null) {
            return Ok((default_mark, None));
        }
        if !matches!(value, Value::Object(_) | Value::Function(_) | Value::Host(_)) {
            return Err(type_error("TransformStream strategy must be a dictionary."));
        }
        let mark = self.read_property(value, "highWaterMark", host)?;
        let mark = if matches!(mark, Value::Undefined) {
            default_mark
        } else {
            let mark = self.primitive_with_hint(mark, false, host)?;
            self.work(mark.bytes())?;
            mark.script_number()?
        };
        let size = self.sink_callback(value, "size", host)?;
        Ok((mark, size))
    }

    pub(super) fn construct_transform_stream(
        &mut self, args: &[Value], new_target: Option<usize>, host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        self.ensure_global_intrinsics("ReadableStream")?;
        let receiver = args.first().unwrap_or(&Value::Undefined);
        if !matches!(receiver, Value::Undefined | Value::Object(_) | Value::Function(_) | Value::Host(_)) {
            return Err(type_error("TransformStream transformer must be an object."));
        }
        let (write_mark, write_size) = self.convert_transform_strategy(args.get(1).unwrap_or(&Value::Undefined), 1.0, host)?;
        let (read_mark, read_size) = self.convert_transform_strategy(args.get(2).unwrap_or(&Value::Undefined), 0.0, host)?;
        let cancel = self.sink_callback(receiver, "cancel", host)?;
        let flush = self.sink_callback(receiver, "flush", host)?;
        let readable_type = if matches!(receiver, Value::Undefined) {
            Value::Undefined
        } else {
            self.read_property(receiver, "readableType", host)?
        };
        let start = self.sink_callback(receiver, "start", host)?;
        let transform = self.sink_callback(receiver, "transform", host)?;
        let writable_type = if matches!(receiver, Value::Undefined) {
            Value::Undefined
        } else {
            self.read_property(receiver, "writableType", host)?
        };
        if !matches!(readable_type, Value::Undefined) || !matches!(writable_type, Value::Undefined) {
            return Err(Fault::exception("RangeError", "TransformStream endpoint types must be undefined."));
        }
        if [read_mark, write_mark].into_iter().any(|mark| mark.is_nan() || mark < 0.0) {
            return Err(Fault::exception("RangeError", "TransformStream highWaterMark must be nonnegative."));
        }
        let prototype = self.deferred_instance_prototype(new_target, STREAM, |runtime| {
            runtime.writable_stream_roots.transform.map(Ordinary::Object)
        }, host)?;
        let retained_receiver = self.copy_value(receiver)?;
        let (id, controller) = self.prepare_fetch_values(|runtime| {
            let id = runtime.new_writable_handle(Handle::Transform(Box::new(Data {
                receiver: retained_receiver, controller: 0, readable: 0, writable: 0,
                transform, flush, cancel, window: None, document_connected: None,
                finish: None, start_observed: None,
                write_observed: None, finish_observed: None, cancel_request: None,
                pending_assimilations: None, child_index: None, retired: false,
            })), prototype)?;
            let window = runtime.stream_endpoint_child_window(id)?;
            runtime.push_transient_value(&Value::Object(id))?;
            let controller = runtime.new_writable_handle(Handle::TransformController(id),
                runtime.writable_stream_roots.transform_controller.map(Ordinary::Object))?;
            let pull = runtime.transform_native_algorithm(Op::Pull, "pull")?;
            let abort = runtime.transform_native_algorithm(Op::Abort, "abort")?;
            let write = runtime.transform_native_algorithm(Op::Write, "write")?;
            let close = runtime.transform_native_algorithm(Op::Flush, "close")?;
            let readable = runtime.allocate_transform_readable(id, pull, read_size, read_mark)?;
            let algorithms = Algorithms {
                receiver: Value::Object(id), write: Some(write), close: Some(close), abort: Some(abort),
                size: write_size, transform: Some(id),
            };
            let writable_prototype = runtime.writable_stream_roots.stream.map(Ordinary::Object);
            let (writable, _) = runtime.allocate_writable_stream(algorithms, write_mark, writable_prototype, host)?;
            let document_connected = if let Some(window) = window {
                if !host.child_window_document_active(window) {
                    return Err(type_error("TransformStream requires an active document."));
                }
                let connected = host.child_window_document_connection(window).map_err(Fault::new)?;
                if !connected.load(Ordering::Acquire) {
                    return Err(type_error("TransformStream requires an active document."));
                }
                Some(connected)
            } else {
                None
            };
            let child_index = if window.is_some() {
                let children = &runtime.promises.child_transforms;
                let available = runtime.limits.heap.retained_values.saturating_sub(runtime.value_bytes);
                let growth = limits::prepare_retained_growth(children, 1, available)?;
                let index = children.len();
                let bytes = growth.added;
                let slots = if bytes == 0 { 1 } else { index + 1 };
                runtime.work(slots * size_of::<usize>())?;
                growth.commit(&mut runtime.promises.child_transforms);
                runtime.promises.child_transforms.push(id);
                runtime.value_bytes += bytes;
                Some(index)
            } else {
                None
            };
            let data = runtime.transform_data_mut(id);
            data.controller = controller;
            data.readable = readable;
            data.writable = writable;
            data.window = window;
            data.document_connected = document_connected;
            data.child_index = child_index;
            Ok((id, controller))
        })?;
        let result = (|| {
            let result = if let Some(start) = start {
                let receiver = self.copy_value(receiver)?;
                self.call_value(Value::Function(start), &[Value::Object(controller)], receiver, host)?
            } else {
                Value::Undefined
            };
            self.require_active_transform(id, host)?;
            let ready = self.promise_for_transform(id, result, host)?;
            self.require_active_transform(id, host)?;
            self.transform_data_mut(id).start_observed = Some(ready);
            self.observe_stream_controller(ready, id, fetch_body_stream::ControllerStep::TransformStart)?;
            Ok(Value::Object(id))
        })();
        if result.is_err() {
            self.retire_transform_stream(id);
        }
        result
    }

    fn transform_native_algorithm(&mut self, op: Op, name: &str) -> Result<usize, Fault> {
        let Value::Function(function) = self.native_function(Builtin::WritableStream(super::Op::Transform(op)), name)?
        else { unreachable!() };
        self.push_transient_root(Edge::Function(function))?;
        Ok(function)
    }

    pub(super) fn transform_write_has_demand(&self, id: usize) -> bool {
        self.transform_readable_has_demand(self.transform_data(id).readable)
    }

    pub(super) fn transform_stream_operation(
        &mut self, op: Op, args: &[Value], this: Value, host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let Value::Object(receiver) = this else {
            return Err(type_error("Invalid TransformStream receiver."));
        };
        let value = args.first().unwrap_or(&Value::Undefined);
        match (op, self.writable_handle(receiver)) {
            (Op::Readable, Some(Handle::Transform(data))) => Ok(Value::Object(data.readable)),
            (Op::Writable, Some(Handle::Transform(data))) => Ok(Value::Object(data.writable)),
            (Op::DesiredSize, Some(Handle::TransformController(id))) => {
                let id = *id;
                self.require_active_transform(id, host)?;
                Ok(self.transform_readable_desired_size(self.transform_data(id).readable))
            }
            (Op::Enqueue, Some(Handle::TransformController(id))) => {
                let id = *id;
                self.require_active_transform(id, host)?;
                self.enqueue_transform_chunk(id, value, host)?;
                Ok(Value::Undefined)
            }
            (Op::Error, Some(Handle::TransformController(id))) => {
                let id = *id;
                self.require_active_transform(id, host)?;
                self.finish_transform_from_controller(id, value, false, host)?;
                Ok(Value::Undefined)
            }
            (Op::Terminate, Some(Handle::TransformController(id))) => {
                let id = *id;
                self.require_active_transform(id, host)?;
                self.with_promise_exception(type_error("TransformStream was terminated."), |runtime, reason| {
                    runtime.finish_transform_from_controller(id, &reason, true, host)
                })?;
                Ok(Value::Undefined)
            }
            (Op::Pull | Op::Write | Op::Flush | Op::Abort, Some(Handle::Transform(_))) => {
                self.require_active_transform(receiver, host)?;
                match op {
                    Op::Pull => {
                        let ready = self.new_stream_reader_promise(true)?;
                        self.observe_stream_controller(ready, receiver, fetch_body_stream::ControllerStep::TransformWake)?;
                        Ok(Value::Undefined)
                    }
                    Op::Write => self.invoke_transform_stage(receiver, Stage::Write, value, host),
                    Op::Flush => self.invoke_transform_stage(receiver, Stage::Flush, value, host),
                    Op::Abort => self.invoke_transform_stage(receiver, Stage::Abort, value, host),
                    _ => unreachable!(),
                }
            }
            _ => Err(type_error("Invalid TransformStream receiver.")),
        }
    }

    fn invoke_transform_stage(
        &mut self, id: usize, stage: Stage, value: &Value, host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let data = self.transform_data(id);
        let finishing = !matches!(stage, Stage::Write);
        if let Some(finish) = data.finish.as_ref().filter(|_| finishing) {
            return Ok(Value::Object(finish.promise));
        }
        let callback = match stage {
            Stage::Write => data.transform,
            Stage::Flush => data.flush,
            Stage::Cancel | Stage::Abort => data.cancel,
        };
        let (controller, receiver) = (Value::Object(data.controller), data.receiver.clone());
        let (output, reason) = self.prepare_stream_iteration(|runtime| {
            let reason = if matches!(stage, Stage::Cancel | Stage::Abort) {
                let bytes = value.bytes();
                runtime.fetch_body_room(bytes)?;
                let reason = runtime.copy_value(value)?;
                runtime.value_bytes += bytes;
                Some(Failure { reason, visibility: runtime.stream_rejection_source() })
            } else {
                None
            };
            let output = runtime.new_stream_reader_promise(false)?;
            runtime.mark_stream_closed_handled(output);
            Ok((output, reason))
        })?;
        if finishing {
            self.transform_data_mut(id).finish = Some(Finish { promise: output, reason });
        }
        let outcome = (|| {
            let result = if let Some(callback) = callback {
                let receiver = self.copy_value(&receiver)?;
                match stage {
                    Stage::Write => {
                        let chunk = self.copy_value(value)?;
                        self.call_value(Value::Function(callback), &[chunk, controller], receiver, host)
                    }
                    Stage::Flush => self.call_value(Value::Function(callback), &[controller], receiver, host),
                    Stage::Cancel | Stage::Abort => {
                        self.call_value(Value::Function(callback), std::slice::from_ref(value), receiver, host)
                    }
                }
            } else if matches!(stage, Stage::Write) {
                self.enqueue_transform_chunk(id, value, host).map(|()| Value::Undefined)
            } else {
                Ok(Value::Undefined)
            };
            if !self.active_transform(id, host) {
                if let Ok(Value::Object(promise)) = result {
                    if self.objects[promise].promise.is_some() {
                        self.mark_stream_closed_handled(promise);
                    }
                }
                self.retire_abandoned_stream_promise(output);
                return Ok(Value::Object(output));
            }
            let completion = result.and_then(|value| self.promise_for_transform(id, value, host));
            let observed = self.complete_stream_callback_promise(completion)?;
            if !self.active_transform(id, host) {
                self.mark_stream_closed_handled(observed);
                self.retire_abandoned_stream_promise(output);
                return Ok(Value::Object(output));
            }
            let data = self.transform_data_mut(id);
            if finishing {
                data.receiver = Value::Undefined;
                data.transform = None;
                data.flush = None;
                data.cancel = None;
            }
            let slot = if finishing { &mut data.finish_observed } else { &mut data.write_observed };
            *slot = Some((observed, output));
            self.observe_stream_iteration(observed, output, fetch_body_stream::IterationReaction::Transform(stage, id))?;
            Ok(Value::Object(output))
        })();
        if outcome.is_err() {
            self.retire_abandoned_stream_promise(output);
            self.retire_transform_stream(id);
        }
        outcome
    }

    pub(in super::super) fn cancel_transform_readable(
        &mut self, id: usize, request: usize, reason: &Value, host: &mut dyn Host,
    ) -> Result<(), Fault> {
        if !self.active_transform(id, host) {
            self.mark_stream_closed_handled(request);
            return Ok(());
        }
        let completion = match self.invoke_transform_stage(id, Stage::Cancel, reason, host) {
            Ok(Value::Object(completion)) => completion,
            Ok(_) => unreachable!(),
            Err(fault) => {
                self.retire_transform_stream(id);
                return Err(fault);
            }
        };
        if !self.active_transform(id, host) {
            self.mark_stream_closed_handled(request);
            return Ok(());
        }
        self.transform_data_mut(id).cancel_request = Some(request);
        let outcome = self.observe_stream_iteration(completion, request, fetch_body_stream::IterationReaction::TransformCancel(id));
        if outcome.is_err() {
            self.retire_transform_stream(id);
        }
        outcome
    }

    pub(in super::super) fn finish_transform_readable_cancel(
        &mut self, id: usize, request: usize, reason: Value,
        visibility: Option<ClassicErrorVisibility>, host: &dyn Host,
    ) -> Result<(), Fault> {
        if !self.active_transform(id, host) {
            return Ok(());
        }
        self.transform_data_mut(id).cancel_request = None;
        let result = match visibility {
            Some(visibility) => self.reject_stream_promise(request, reason, visibility),
            None => self.promise_settle(request, Value::Undefined, false),
        };
        if result.is_err() {
            self.retire_abandoned_stream_promise(request);
            self.retire_transform_stream(id);
        }
        result
    }

    pub(in super::super) fn active_transform(&mut self, id: usize, host: &dyn Host) -> bool {
        let data = self.transform_data(id);
        if data.retired {
            return false;
        }
        if self.transform_stream_inactive(id)
            || data.window.is_some_and(|window| !host.child_window_document_active(window))
        {
            self.retire_transform_stream(id);
            return false;
        }
        true
    }

    fn require_active_transform(&mut self, id: usize, host: &dyn Host) -> Result<(), Fault> {
        if self.active_transform(id, host) { Ok(()) } else {
            Err(type_error("TransformStream requires an active document."))
        }
    }

    pub(in super::super) fn start_transform_endpoints(
        &mut self, id: usize, rejection: Option<(Value, ClassicErrorVisibility)>, host: &mut dyn Host,
    ) -> Result<(), Fault> {
        if !self.active_transform(id, host) {
            return Ok(());
        }
        let data = self.transform_data_mut(id);
        data.start_observed = None;
        let (readable, writable) = (data.readable, data.writable);
        let result = (|| {
            let writable_rejection = if let Some((reason, visibility)) = &rejection {
                Some((self.copy_value(reason)?, *visibility))
            } else {
                None
            };
            self.continue_writable_sink(writable, Step::Start, writable_rejection, host)?;
            if self.active_transform(id, host) {
                self.continue_programmable_readable_stream(readable, fetch_body_stream::ControllerStep::Start, rejection, host)?;
            }
            Ok(())
        })();
        if result.is_err() {
            self.retire_transform_stream(id);
        }
        result
    }

    pub(in super::super) fn wake_transform_stream(&mut self, id: usize, host: &mut dyn Host) -> Result<(), Fault> {
        if !self.active_transform(id, host) {
            return Ok(());
        }
        let result = self.advance_writable_sink(self.transform_data(id).writable, host);
        if result.is_err() {
            self.retire_transform_stream(id);
        }
        result
    }

    pub(in super::super) fn continue_transform_stream(
        &mut self, id: usize, stage: Stage, output: usize, value: Value,
        rejection: Option<ClassicErrorVisibility>, host: &mut dyn Host,
    ) -> Result<(), Fault> {
        if !self.active_transform(id, host) {
            self.retire_abandoned_stream_promise(output);
            return Ok(());
        }
        let data = self.transform_data_mut(id);
        if matches!(stage, Stage::Write) {
            data.write_observed = None;
        } else {
            data.finish_observed = None;
        }
        let reason = self.transform_data_mut(id).finish.as_mut()
            .filter(|finish| finish.promise == output).and_then(|finish| finish.reason.take());
        let reason_bytes = reason.as_ref().map_or(0, |failure| failure.reason.bytes());
        let result = self.complete_transform_stage(id, stage, output, value, rejection, reason.as_ref(), host);
        drop(reason);
        self.value_bytes -= reason_bytes;
        if result.is_err() {
            self.retire_abandoned_stream_promise(output);
            self.retire_transform_stream(id);
        }
        result
    }

    fn complete_transform_stage(
        &mut self, id: usize, stage: Stage, output: usize, value: Value,
        rejection: Option<ClassicErrorVisibility>, reason: Option<&Failure>, host: &mut dyn Host,
    ) -> Result<(), Fault> {
        let data = self.transform_data(id);
        let (readable, writable) = (data.readable, data.writable);
        if let Some(visibility) = rejection {
            match stage {
                Stage::Cancel => self.error_transform_writable(writable, &value, visibility, host)?,
                Stage::Flush | Stage::Abort => self.finish_default_branch(readable, Some((&value, visibility)), host)?,
                Stage::Write => self.fail_transform(id, &value, visibility, host)?,
            }
            return self.reject_stream_promise(output, value, visibility);
        }
        match stage {
            Stage::Write => {}
            Stage::Flush | Stage::Abort => {
                if let Some((reason, visibility)) = self.transform_readable_failure(readable)? {
                    return self.reject_stream_promise(output, reason, visibility);
                }
                let failure = reason.map(|failure| (&failure.reason, failure.visibility));
                self.finish_default_branch(readable, failure, host)?;
                if !self.active_transform(id, host) {
                    self.retire_abandoned_stream_promise(output);
                    return Ok(());
                }
            }
            Stage::Cancel => {
                if self.sink(writable).state == State::Errored {
                    let size = self.sink(writable).failure.as_ref().unwrap().reason.bytes();
                    self.fetch_body_room(size)?;
                    self.work_as(size, WorkKind::ValueCopy)?;
                    let failure = self.sink(writable).failure.as_ref().unwrap().clone();
                    return self.reject_stream_promise(output, failure.reason, failure.visibility);
                }
                let failure = reason.unwrap();
                self.error_transform_writable(writable, &failure.reason, failure.visibility, host)?;
            }
        }
        self.promise_settle(output, Value::Undefined, false)
    }

    fn fail_transform(
        &mut self, id: usize, reason: &Value, visibility: ClassicErrorVisibility, host: &mut dyn Host,
    ) -> Result<(), Fault> {
        let data = self.transform_data(id);
        let (readable, writable) = (data.readable, data.writable);
        self.finish_default_branch(readable, Some((reason, visibility)), host)?;
        self.error_transform_writable(writable, reason, visibility, host)
    }

    fn finish_transform_from_controller(
        &mut self, id: usize, reason: &Value, terminate: bool, host: &mut dyn Host,
    ) -> Result<(), Fault> {
        let data = self.transform_data(id);
        let (readable, writable) = (data.readable, data.writable);
        let open = self.transform_readable_can_enqueue(readable);
        let state = self.sink(writable).state;
        let visibility = self.stream_rejection_source();
        let result = (|| {
            self.finish_default_branch(readable, (!terminate).then_some((reason, visibility)), host)?;
            if self.active_transform(id, host) {
                self.error_transform_writable(writable, reason, visibility, host)?;
            }
            Ok(())
        })();
        if result.is_err() && (open != self.transform_readable_can_enqueue(readable)
            || state != self.sink(writable).state || !open)
        {
            self.retire_transform_stream(id);
        }
        result
    }

    fn error_transform_writable(
        &mut self, writable: usize, reason: &Value, visibility: ClassicErrorVisibility, host: &mut dyn Host,
    ) -> Result<(), Fault> {
        if self.sink(writable).state == State::Writable {
            let reason = self.copy_value(reason)?;
            self.start_writable_error(writable, Failure { reason, visibility }, true, host)?;
        }
        Ok(())
    }

    fn enqueue_transform_chunk(&mut self, id: usize, value: &Value, host: &mut dyn Host) -> Result<(), Fault> {
        let data = self.transform_data(id);
        let (readable, writable) = (data.readable, data.writable);
        if !self.transform_readable_can_enqueue(readable) {
            return Err(type_error("TransformStream readable endpoint is closed or errored."));
        }
        let result = self.enqueue_programmable_stream(readable, value, host);
        if !self.active_transform(id, host) {
            return Ok(());
        }
        if result.is_err() {
            let propagated = (|| {
                if let Some((reason, visibility)) = self.transform_readable_failure(readable)? {
                    self.error_transform_writable(writable, &reason, visibility, host)?;
                    return Ok(Some(Fault::thrown(reason).through_classic_source(visibility)));
                }
                Ok(None)
            })();
            match propagated {
                Ok(Some(fault)) => return Err(fault),
                Ok(None) => {}
                Err(fault) => {
                    self.retire_transform_stream(id);
                    return Err(fault);
                }
            }
        }
        result
    }

    pub(in super::super) fn retire_inactive_transforms(&mut self, host: &dyn Host) -> Result<(), Fault> {
        self.work(self.promises.child_transforms.len())?;
        for index in (0..self.promises.child_transforms.len()).rev() {
            if let Some(&id) = self.promises.child_transforms.get(index) {
                self.active_transform(id, host);
            }
        }
        Ok(())
    }

    pub(in super::super) fn retire_transform_stream(&mut self, id: usize) {
        let Some(Handle::Transform(data)) = self.writable_handle(id) else { return };
        if data.retired {
            return;
        }
        let data = self.transform_data_mut(id);
        data.retired = true;
        data.document_connected = None;
        data.receiver = Value::Undefined;
        data.transform = None;
        data.flush = None;
        data.cancel = None;
        let (readable, writable) = (data.readable, data.writable);
        let start = data.start_observed.take();
        let observations = [data.write_observed.take(), data.finish_observed.take()];
        let cancel_request = data.cancel_request.take();
        let finish = data.finish.take();
        let index = data.child_index.take();
        if let Some(index) = index {
            self.promises.child_transforms.swap_remove(index);
            if let Some(&moved) = self.promises.child_transforms.get(index) {
                self.transform_data_mut(moved).child_index = Some(index);
            }
            if self.promises.child_transforms.is_empty() {
                self.value_bytes -= self.promises.child_transforms.capacity() * size_of::<usize>();
                self.promises.child_transforms = Vec::new();
            }
        }
        // Pending producer observers are unlinked once per affected producer.
        // Jobs already in the FIFO recheck the owner at dispatch.
        self.schedule_transform_observer_cleanup(start, observations);
        while let Some(promise) = self.transform_data(id).pending_assimilations {
            self.retire_abandoned_stream_promise(promise);
        }
        if let Some(request) = cancel_request {
            self.retire_abandoned_stream_promise(request);
        }
        for (_, output) in observations.into_iter().flatten() {
            self.retire_abandoned_stream_promise(output);
        }
        if let Some(finish) = finish {
            self.value_bytes -= finish.reason.map_or(0, |failure| failure.reason.bytes());
            self.retire_abandoned_stream_promise(finish.promise);
        }
        self.retire_transform_readable_consumers(readable);
        self.retire_default_branch(readable);
        if self.sink(writable).state != State::Closed {
            self.retire_writable_sink_now(writable, None);
        }
    }
}
