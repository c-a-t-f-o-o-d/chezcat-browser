//! Native readable-to-writable pipe state and ownership.
use super::*;
use crate::javascript::writable_stream::Op as WriteOp;

#[derive(Clone, Copy, Default)]
struct Options {
    prevent_abort: bool,
    prevent_cancel: bool,
    prevent_close: bool,
    signal: Option<u32>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in super::super) enum PipeStep {
    Ready,
    Read,
    Write,
    SourceClosed,
    Signal,
    SinkClosed,
    Close,
    Abort,
    Cancel,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shutdown {
    Close,
    SourceFailed,
    SinkFailed,
    SignalAborted,
}

#[derive(Clone)]
struct Failure {
    reason: Value,
    visibility: ClassicErrorVisibility,
}

pub(in super::super) struct Pipe {
    output: usize,
    reader: usize,
    writer: usize,
    caller: Option<u32>,
    options: Options,
    read: Option<usize>,
    windows: [Option<u32>; 3],
    source_closed: bool,
    waiting_for_ready: bool,
    writes: usize,
    shutdown: Option<Shutdown>,
    failure: Option<Failure>,
    abort_claimed: bool,
    drain_claimed_read: bool,
    observers: Vec<usize>,
    finalizing: bool,
    actions: usize,
}

impl Pipe {
    pub(in super::super) fn reachability_cost(&self) -> usize {
        5 + self.observers.len()
    }

    pub(in super::super) fn reachability_edges(&self, add: &mut impl FnMut(Edge)) {
        for id in [self.output, self.reader, self.writer] {
            add(Edge::Object(id));
        }
        for &promise in &self.observers {
            add(Edge::Object(promise));
        }
        if let Some(read) = self.read {
            add(Edge::Object(read));
        }
        if let Some(failure) = &self.failure {
            Edge::value(&failure.reason, add);
        }
    }
}

impl Runtime {
    fn convert_stream_pipe_options(
        &mut self, value: &Value, host: &mut dyn Host,
    ) -> Result<Options, Fault> {
        if matches!(value, Value::Undefined | Value::Null) {
            return Ok(Options::default());
        }
        if !matches!(value, Value::Object(_) | Value::Function(_) | Value::Host(_)) {
            return Err(type_error("StreamPipeOptions must be a dictionary."));
        }
        let prevent_abort = self.read_property(value, "preventAbort", host)?.truthy();
        let prevent_cancel = self.read_property(value, "preventCancel", host)?.truthy();
        let prevent_close = self.read_property(value, "preventClose", host)?.truthy();
        let signal = match self.read_property(value, "signal", host)? {
            Value::Undefined => None,
            signal => Some(host.abort_signal_argument(&signal).map_err(|error| match error {
                abort_interface::ArgumentError::TypeError(message) => Fault::exception("TypeError", message),
                abort_interface::ArgumentError::Fatal(message) => Fault::new(message),
            })?),
        };
        Ok(Options { prevent_abort, prevent_cancel, prevent_close, signal })
    }

    pub(in super::super) fn stream_pipe_builtin(
        &mut self, operation: Op, this: Value, args: &[Value], host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let through = matches!(operation, Op::PipeThrough);
        let result = self.prepare_stream_pipe_operation(through, &this, args, host);
        match result {
            Ok(value) => Ok(value),
            Err(fault) if !through => self.rejected_native_operation(fault),
            Err(fault) => Err(fault),
        }
    }

    fn prepare_stream_pipe_operation(
        &mut self, through: bool, this: &Value, args: &[Value], host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let source = self.checked_reader_stream(this, host)?;
        let destination = args.first().unwrap_or(&Value::Undefined);
        let (returned, destination) = if through {
            if !matches!(destination, Value::Object(_) | Value::Function(_) | Value::Host(_)) {
                return Err(type_error("pipeThrough requires readable and writable streams."));
            }
            let readable = self.read_property(destination, "readable", host)?;
            self.checked_reader_stream(&readable, host)?;
            // The second getter may allocate or collect ordinary values.
            self.push_transient_value(&readable)?;
            (Some(readable), self.read_property(destination, "writable", host)?)
        } else {
            (None, self.copy_value(destination)?)
        };
        let Value::Object(destination) = destination else {
            return Err(type_error("A genuine WritableStream is required."));
        };
        if self.writable_stream_locked(destination).is_none() {
            return Err(type_error("A genuine WritableStream is required."));
        }
        self.push_transient_value(&Value::Object(destination))?;
        let options = self.convert_stream_pipe_options(args.get(1).unwrap_or(&Value::Undefined), host)?;
        let caller = self.native_access_caller
            .unwrap_or_else(|| self.browser_global.map(|(window, _)| window));
        if let Some(caller) = caller {
            host.validate_fetch_request_owner(caller).map_err(Fault::new)?;
        }
        let output = self.start_stream_pipe(source, destination, caller, options, returned.is_some(), host)?;
        Ok(returned.unwrap_or(Value::Object(output)))
    }

    fn start_stream_pipe(
        &mut self, source: usize, destination: usize, caller: Option<u32>, options: Options,
        through: bool, host: &mut dyn Host,
    ) -> Result<usize, Fault> {
        if self.writable_stream_locked(destination) != Some(false) {
            return Err(type_error("WritableStream is already locked."));
        }
        let windows = [
            self.stream_endpoint_child_window(source)?, self.stream_endpoint_child_window(destination)?,
            caller.filter(|&window| host.window_context(window).is_some()),
        ];
        if windows.into_iter().flatten().any(|window| !host.child_window_document_active(window)) {
            return Err(type_error("Stream piping requires active endpoint documents."));
        }
        let reason = match options.signal {
            Some(signal) => Some(host.call(signal, abort_interface::REASON, &[]).map_err(Fault::new)?),
            None => None,
        }.filter(|reason| !matches!(reason, Value::Undefined));
        let storage = self.limits.heap.retained_values.saturating_sub(self.value_bytes);
        let growth = limits::prepare_retained_growth(&self.promises.pipes, 1, storage)?;
        let moves = if growth.added == 0 { 1 } else { self.promises.pipes.len().saturating_add(1) };
        self.work(size_of::<Pipe>().saturating_mul(moves))?;
        // Reserve the pipe backing as well as the unpublished identities.
        let output = self.prepare_stream_iteration(|runtime| {
            runtime.fetch_body_room(growth.added)?;
            runtime.value_bytes += growth.added;
            let output = runtime.new_stream_reader_promise(false)?;
            let writer = runtime.acquire_stream_pipe_writer(destination)?;
            let realm = runtime.objects[source].realm;
            let reader = runtime.with_intrinsic_realm(realm, |runtime| {
                let prototype = runtime.stream_reader_prototype(false);
                runtime.acquire_stream_reader(source, false, prototype, host)
            });
            let reader = match reader {
                Ok(Value::Object(reader)) => reader,
                Ok(_) => unreachable!(),
                Err(fault) => {
                    runtime.detach_stream_pipe_writer(writer);
                    return Err(fault);
                }
            };
            let Handle::Reader { iteration, .. } =
                &mut runtime.objects[reader].fetch_body_stream.as_mut().unwrap().0
            else { unreachable!() };
            *iteration = Some(output);
            if let Some(Handle::Stream { owner: Some(owner), .. }) = runtime.body_handle(source) {
                runtime.buffered_body_mut(owner).pipe_disturbed = true;
            }
            growth.commit(&mut runtime.promises.pipes);
            runtime.promises.pipes.push(Pipe {
                output, reader, writer, caller, options, read: None, windows, source_closed: false,
                waiting_for_ready: false, writes: 0, shutdown: None, failure: None,
                abort_claimed: false, drain_claimed_read: false, observers: Vec::new(),
                finalizing: false, actions: 0,
            });
            Ok(output)
        })?;
        if through {
            self.mark_stream_closed_handled(output);
        }
        let started = if let Some(reason) = reason {
            let failure = Failure { reason, visibility: self.stream_rejection_source() };
            self.request_pipe_shutdown(output, Shutdown::SignalAborted, Some(failure), host)
        } else {
            self.observe_pipe_endpoints(output, host)
                .and_then(|()| self.pump_stream_pipe(output, host))
        };
        if let Err(fault) = started {
            // An observer or already queued job can hold this output identity.
            // Abandon it in place so that work cannot reach a reused object ID.
            self.retire_stream_pipe(output, true);
            return Err(fault);
        }
        Ok(output)
    }

    pub(in super::super) fn stream_endpoint_child_window(&mut self, object: usize) -> Result<Option<u32>, Fault> {
        let Some(realm) = self.objects[object].realm else { return Ok(None) };
        self.with_intrinsic_realm(Some(realm), |runtime| Ok(runtime.browser_global.map(|(window, _)| window)))
    }

    fn stream_pipe_index(&mut self, output: usize) -> Result<Option<usize>, Fault> {
        self.work(self.promises.pipes.len())?;
        Ok(self.promises.pipes.iter().position(|pipe| pipe.output == output))
    }

    fn observe_pipe_endpoints(&mut self, output: usize, host: &mut dyn Host) -> Result<(), Fault> {
        let Some(index) = self.stream_pipe_index(output)? else { return Ok(()) };
        let Pipe { reader, writer, .. } = self.promises.pipes[index];
        let (_, _, readable_closed) = self.checked_body_reader(&Value::Object(reader))?;
        let Value::Object(writable_closed) =
            self.writable_stream_builtin(WriteOp::Closed, &[], Value::Object(writer), host)?
        else { unreachable!() };
        self.mark_stream_closed_handled(readable_closed);
        // Inspect already terminal endpoints in propagation order before
        // arming observers. A forward close can never hide a stored sink error.
        let terminal = if self.stream_promise_rejected(readable_closed) {
            Some((readable_closed, PipeStep::SourceClosed))
        } else if self.stream_promise_rejected(writable_closed) {
            Some((writable_closed, PipeStep::SinkClosed))
        } else if self.stream_promise_fulfilled(readable_closed) {
            Some((readable_closed, PipeStep::SourceClosed))
        } else {
            None
        };
        if let Some((promise, step)) = terminal {
            return self.observe_pipe_promise(output, promise, step);
        }
        self.observe_pipe_promise(output, readable_closed, PipeStep::SourceClosed)?;
        self.observe_pipe_promise(output, writable_closed, PipeStep::SinkClosed)
    }

    fn observe_pipe_promise(&mut self, output: usize, promise: usize, step: PipeStep) -> Result<(), Fault> {
        let Some(index) = self.stream_pipe_index(output)? else { return Ok(()) };
        let observers = &self.promises.pipes[index].observers;
        let storage = self.limits.heap.retained_values.saturating_sub(self.value_bytes);
        let growth = limits::prepare_retained_growth(observers, 1, storage)?;
        let moved = if growth.added == 0 { 1 } else { observers.len().saturating_add(1) };
        self.work(size_of::<usize>().saturating_mul(moved))?;
        self.value_bytes += growth.added;
        let observers = &mut self.promises.pipes[index].observers;
        growth.commit(observers);
        observers.push(promise);
        self.observe_stream_iteration(promise, output, IterationReaction::Pipe(step, Some(promise)))
    }

    fn pump_stream_pipe(&mut self, output: usize, host: &mut dyn Host) -> Result<(), Fault> {
        let Some(index) = self.stream_pipe_index(output)? else { return Ok(()) };
        let pipe = &mut self.promises.pipes[index];
        if pipe.shutdown.is_some() || pipe.read.is_some() || pipe.waiting_for_ready {
            return Ok(());
        }
        pipe.waiting_for_ready = true;
        let writer = pipe.writer;
        let Value::Object(ready) =
            self.writable_stream_builtin(WriteOp::Ready, &[], Value::Object(writer), host)?
        else { unreachable!() };
        self.observe_pipe_promise(output, ready, PipeStep::Ready)
    }

    pub(super) fn record_pipe_pending_read(&mut self, output: usize, promise: usize) -> Result<(), Fault> {
        // Async iteration shares ReadInternal, but its reader association
        // identifies an iterator rather than a pipe's native result Promise.
        if matches!(self.body_handle(output), Some(Handle::Iterator { .. })) {
            return Ok(());
        }
        if let Some(index) = self.stream_pipe_index(output)? {
            self.promises.pipes[index].read = Some(promise);
        }
        Ok(())
    }

    fn read_stream_pipe_chunk(&mut self, output: usize, host: &mut dyn Host) -> Result<(), Fault> {
        let Some(index) = self.stream_pipe_index(output)? else { return Ok(()) };
        let pipe = &mut self.promises.pipes[index];
        pipe.waiting_for_ready = false;
        if pipe.shutdown.is_some() {
            return Ok(());
        }
        let (reader, writer) = (pipe.reader, pipe.writer);
        if self.pipe_destination_closed(writer) {
            return self.refuse_closed_pipe_destination(output, host);
        }
        if !self.pipe_destination_can_drain(writer) {
            return Ok(());
        }
        let realm = self.objects[reader].realm;
        let Value::Object(read) = self.with_intrinsic_realm(realm, |runtime| {
            runtime.fetch_body_stream_builtin(Op::ReadInternal, &[], Value::Object(reader), host)
        })? else { unreachable!() };
        if let Some(index) = self.stream_pipe_index(output)? {
            self.promises.pipes[index].read = Some(read);
        }
        self.mark_stream_closed_handled(read);
        self.observe_pipe_promise(output, read, PipeStep::Read)
    }

    fn write_stream_pipe_chunk(&mut self, output: usize, chunk: Value, host: &mut dyn Host) -> Result<(), Fault> {
        let Some(index) = self.stream_pipe_index(output)? else { return Ok(()) };
        let pipe = &mut self.promises.pipes[index];
        let writer = pipe.writer;
        pipe.writes += 1;
        let realm = self.objects[writer].realm;
        let write = self.with_intrinsic_realm(realm, |runtime| {
            runtime.stream_pipe_write(output, writer, &chunk, host)
        })?;
        let Value::Object(write) = write else { return Ok(()) };
        self.mark_stream_closed_handled(write);
        self.observe_pipe_promise(output, write, PipeStep::Write)?;
        let Some(index) = self.stream_pipe_index(output)? else { return Ok(()) };
        if self.promises.pipes[index].shutdown.is_some() {
            return self.advance_pipe_shutdown(output, host);
        }
        if self.promises.pipes[index].source_closed {
            return self.request_pipe_shutdown(output, Shutdown::Close, None, host);
        }
        self.pump_stream_pipe(output, host)
    }

    fn request_pipe_shutdown(
        &mut self, output: usize, shutdown: Shutdown, failure: Option<Failure>, host: &mut dyn Host,
    ) -> Result<(), Fault> {
        if self.record_pipe_shutdown(output, shutdown, failure)? {
            self.advance_pipe_shutdown(output, host)?;
        }
        Ok(())
    }

    fn record_pipe_shutdown(
        &mut self, output: usize, shutdown: Shutdown, failure: Option<Failure>,
    ) -> Result<bool, Fault> {
        let Some(index) = self.stream_pipe_index(output)? else { return Ok(false) };
        if self.promises.pipes[index].shutdown.is_some() {
            return Ok(false);
        }
        let bytes = failure.as_ref().map_or(0, |failure| failure.reason.bytes());
        self.fetch_body_room(bytes)?;
        self.value_bytes += bytes;
        let pipe = &mut self.promises.pipes[index];
        pipe.shutdown = Some(shutdown);
        pipe.failure = failure;
        Ok(true)
    }

    fn advance_pipe_shutdown(&mut self, output: usize, host: &mut dyn Host) -> Result<(), Fault> {
        let Some(index) = self.stream_pipe_index(output)? else { return Ok(()) };
        let pipe = &self.promises.pipes[index];
        let Some(shutdown) = pipe.shutdown else { return Ok(()) };
        let drain = self.pipe_destination_can_drain(pipe.writer);
        let drain_read = pipe.read.is_some_and(|read| {
            if shutdown == Shutdown::SignalAborted {
                pipe.drain_claimed_read
            } else {
                self.stream_promise_fulfilled(read)
            }
        });
        if pipe.abort_claimed || pipe.finalizing || drain && (pipe.writes != 0 || drain_read)
        {
            return Ok(());
        }
        let can_signal_abort = self.pipe_destination_accepts_abort(pipe.writer);
        let pipe = &mut self.promises.pipes[index];
        let Options { prevent_abort, prevent_cancel, prevent_close, .. } = pipe.options;
        let close = shutdown == Shutdown::Close && !prevent_close;
        let abort = !prevent_abort && (shutdown == Shutdown::SourceFailed
            || shutdown == Shutdown::SignalAborted && can_signal_abort);
        let cancel = matches!(shutdown, Shutdown::SinkFailed | Shutdown::SignalAborted) && !prevent_cancel;
        pipe.finalizing = true;
        pipe.actions = usize::from(close || abort) + usize::from(cancel);
        if pipe.actions == 0 {
            return self.finish_stream_pipe(output, None);
        }

        let (reader, writer) = (pipe.reader, pipe.writer);
        if close || abort {
            let step = if close { PipeStep::Close } else { PipeStep::Abort };
            let reason = if abort { self.copy_pipe_shutdown_reason(output)? } else { Value::Undefined };
            let realm = self.objects[writer].realm;
            let request = self.with_intrinsic_realm(realm, |runtime| {
                if close {
                    runtime.close_pipe_destination(writer, host)
                } else {
                    runtime.stream_pipe_abort(output, writer, &reason, host)
                }
            })?;
            let Value::Object(request) = request else { return Ok(()) };
            self.mark_stream_closed_handled(request);
            self.observe_pipe_promise(output, request, step)?;
        }
        if cancel && self.validate_stream_pipe_work(output, host)? {
            let Handle::Reader { closed, .. } = self.body_handle(reader).unwrap() else { unreachable!() };
            // The private closed Promise tracks the source state for every supported reader.
            // Read it after any authored sink abort, which may close or error the source.
            if shutdown == Shutdown::SignalAborted && !self.stream_promise_pending(closed) {
                let Some(index) = self.stream_pipe_index(output)? else { return Ok(()) };
                let pipe = &mut self.promises.pipes[index];
                pipe.actions -= 1;
                if pipe.actions == 0 {
                    self.finish_stream_pipe(output, None)?;
                }
                return Ok(());
            }
            let reason = self.copy_pipe_shutdown_reason(output)?;
            let realm = self.objects[reader].realm;
            let Value::Object(request) = self.with_intrinsic_realm(realm, |runtime| {
                runtime.fetch_body_stream_builtin(Op::CancelReader, &[reason], Value::Object(reader), host)
            })? else { unreachable!() };
            self.mark_stream_closed_handled(request);
            self.observe_pipe_promise(output, request, PipeStep::Cancel)?;
        }
        Ok(())
    }

    fn copy_pipe_shutdown_reason(&mut self, output: usize) -> Result<Value, Fault> {
        let Some(index) = self.stream_pipe_index(output)? else { return Ok(Value::Undefined) };
        let Some(failure) = self.promises.pipes[index].failure.as_ref() else { return Ok(Value::Undefined) };
        self.work_as(failure.reason.bytes(), WorkKind::ValueCopy)?;
        Ok(self.promises.pipes[index].failure.as_ref().unwrap().reason.clone())
    }

    fn finish_stream_pipe(&mut self, output: usize, failure: Option<Failure>) -> Result<(), Fault> {
        let Some(pipe) = self.retire_stream_pipe(output, false) else { return Ok(()) };
        let result = if let Some(failure) = failure.or(pipe.failure) {
            self.reject_stream_promise(output, failure.reason, failure.visibility)
        } else {
            self.promise_settle(output, Value::Undefined, false)
        };
        if result.is_err() {
            self.retire_abandoned_stream_promise(output);
        }
        result
    }

    pub(super) fn retire_stream_pipe(&mut self, output: usize, abandon: bool) -> Option<Pipe> {
        let index = self.promises.pipes.iter().position(|pipe| pipe.output == output)?;
        Some(self.detach_stream_pipe(index, abandon))
    }

    fn detach_stream_pipe(&mut self, index: usize, abandon: bool) -> Pipe {
        let pipe = self.promises.pipes.remove(index);
        for &promise in &pipe.observers {
            self.unlink_stream_native_observer(promise, pipe.output);
        }
        self.value_bytes -= pipe.observers.capacity() * size_of::<usize>();
        self.detach_stream_pipe_writer(pipe.writer);
        if let Some(Handle::Reader { closed, .. }) = self.body_handle(pipe.reader) {
            self.detach_retired_iteration_reader(pipe.reader);
            self.retire_abandoned_stream_promise(closed);
        }
        if let Some(failure) = &pipe.failure {
            self.value_bytes -= failure.reason.bytes();
        }
        if self.promises.pipes.is_empty() {
            self.value_bytes -= self.promises.pipes.capacity() * size_of::<Pipe>();
            self.promises.pipes = Vec::new();
        }
        if abandon {
            self.retire_abandoned_stream_promise(pipe.output);
        }
        pipe
    }

    pub(in super::super) fn retire_stream_pipes(&mut self) {
        while !self.promises.pipes.is_empty() {
            self.detach_stream_pipe(self.promises.pipes.len() - 1, true);
        }
    }

    pub(in super::super) fn retire_inactive_stream_pipes(&mut self, host: &dyn Host) -> Result<(), Fault> {
        self.work(self.promises.pipes.len())?;
        for index in (0..self.promises.pipes.len()).rev() {
            if self.pipe_endpoint_is_inactive(index, host) {
                self.work(self.promises.pipes.len() - index)?;
                self.detach_stream_pipe(index, true);
            }
        }
        Ok(())
    }

    fn pipe_endpoint_is_inactive(&self, index: usize, host: &dyn Host) -> bool {
        self.promises.pipes[index].windows.into_iter().flatten()
            .any(|window| !host.child_window_document_active(window))
    }

    pub(in super::super) fn claim_stream_pipe_aborts(&mut self, signal: u32) -> Result<(), Fault> {
        self.work(self.promises.pipes.len())?;
        for index in 0..self.promises.pipes.len() {
            let pipe = &self.promises.pipes[index];
            if pipe.shutdown.is_some() || pipe.options.signal != Some(signal) {
                continue;
            }
            let drain = pipe.read.is_some_and(|read| self.stream_promise_fulfilled(read));
            let pipe = &mut self.promises.pipes[index];
            pipe.shutdown = Some(Shutdown::SignalAborted);
            pipe.abort_claimed = true;
            pipe.drain_claimed_read = drain;
        }
        Ok(())
    }

    pub(in super::super) fn run_claimed_stream_pipe_aborts(
        &mut self, signal: u32, host: &mut dyn Host,
    ) -> Result<(), Fault> {
        loop {
            self.work(self.promises.pipes.len())?;
            let Some(index) = self.promises.pipes.iter().position(|pipe|
                pipe.abort_claimed && pipe.options.signal == Some(signal)
            ) else { return Ok(()) };
            let output = self.promises.pipes[index].output;
            let Some(index) = self.active_pipe_index(output, host)? else { continue };
            let reason = host.stream_pipe_abort_reason(signal).map_err(Fault::new)?;
            let bytes = reason.bytes();
            self.fetch_body_room(bytes)?;
            self.value_bytes += bytes;
            let failure = Failure { reason, visibility: self.stream_rejection_source() };
            let writer = self.promises.pipes[index].writer;
            let pipe = &mut self.promises.pipes[index];
            pipe.abort_claimed = false;
            pipe.failure = Some(failure);
            if self.pipe_destination_can_drain(writer) {
                self.enqueue_pipe_shutdown(output)?;
            } else {
                // No drain wait: the abort algorithm can begin before the event.
                self.run_stream_pipe_reaction(PipeStep::Signal, output, None, Value::Undefined, None, host)?;
            }
        }
    }

    fn active_pipe_index(&mut self, output: usize, host: &dyn Host) -> Result<Option<usize>, Fault> {
        let Some(index) = self.stream_pipe_index(output)? else { return Ok(None) };
        let caller = self.promises.pipes[index].caller;
        if self.pipe_endpoint_is_inactive(index, host)
            || caller.is_some_and(|caller| host.validate_fetch_request_owner(caller).is_err())
        {
            self.detach_stream_pipe(index, true);
            return Ok(None);
        }
        Ok(Some(index))
    }

    pub(in super::super) fn validate_stream_pipe_work(&mut self, output: usize, host: &dyn Host) -> Result<bool, Fault> {
        self.active_pipe_index(output, host).map(|index| index.is_some())
    }

    pub(in super::super) fn run_stream_pipe_reaction(
        &mut self, step: PipeStep, output: usize, promise: Option<usize>, value: Value,
        rejection: Option<ClassicErrorVisibility>, host: &mut dyn Host,
    ) -> Result<(), Fault> {
        let Some(index) = self.active_pipe_index(output, host)? else { return Ok(()) };
        if let Some(promise) = promise {
            self.work(self.promises.pipes[index].observers.len())?;
            let observers = &mut self.promises.pipes[index].observers;
            if let Some(position) = observers.iter().position(|&id| id == promise) {
                observers.swap_remove(position);
            }
        }
        let caller = self.promises.pipes[index].caller;
        let previous = self.native_access_caller.replace(caller);
        let result = self.complete_pipe_step(index, step, output, value, rejection, host);
        self.native_access_caller = previous;
        if result.is_err() {
            self.retire_stream_pipe(output, true);
        }
        result
    }

    fn refuse_closed_pipe_destination(&mut self, output: usize, host: &mut dyn Host) -> Result<(), Fault> {
        self.with_promise_exception(type_error("WritableStream closed before piping completed."), |runtime, reason| {
            let visibility = runtime.stream_rejection_source();
            runtime.request_pipe_shutdown(output, Shutdown::SinkFailed, Some(Failure { reason, visibility }), host)
        })
    }

    fn complete_pipe_step(
        &mut self, index: usize, step: PipeStep, output: usize, value: Value,
        rejection: Option<ClassicErrorVisibility>, host: &mut dyn Host,
    ) -> Result<(), Fault> {
        let pipe = &mut self.promises.pipes[index];
        if step == PipeStep::Write {
            pipe.writes -= 1;
        }
        if step == PipeStep::Read {
            pipe.read = None;
        }
        if pipe.shutdown.is_some() {
            return match step {
                PipeStep::Close | PipeStep::Abort | PipeStep::Cancel if pipe.finalizing => {
                    pipe.actions -= 1;
                    if rejection.is_some() || pipe.actions == 0 {
                        self.finish_stream_pipe(output, rejection.map(|visibility| Failure { reason: value, visibility }))
                    } else {
                        Ok(())
                    }
                }
                PipeStep::Read if !pipe.finalizing
                    && (pipe.shutdown != Some(Shutdown::SignalAborted) || pipe.drain_claimed_read) => {
                    let writer = pipe.writer;
                    if rejection.is_none() && self.pipe_destination_can_drain(writer)
                        && !self.read_property(&value, "done", host)?.truthy()
                    {
                        let chunk = self.read_property(&value, "value", host)?;
                        self.write_stream_pipe_chunk(output, chunk, host)
                    } else {
                        self.advance_pipe_shutdown(output, host)
                    }
                }
                PipeStep::Write | PipeStep::Signal => self.advance_pipe_shutdown(output, host),
                _ => Ok(()),
            };
        }
        if let Some(visibility) = rejection {
            let shutdown = match step {
                PipeStep::SourceClosed | PipeStep::Read => Shutdown::SourceFailed,
                _ => Shutdown::SinkFailed,
            };
            return self.request_pipe_shutdown(output, shutdown, Some(Failure { reason: value, visibility }), host);
        }
        match step {
            PipeStep::Ready => self.read_stream_pipe_chunk(output, host),
            PipeStep::Read if self.read_property(&value, "done", host)?.truthy() => {
                self.request_pipe_shutdown(output, Shutdown::Close, None, host)
            }
            PipeStep::Read => {
                let chunk = self.read_property(&value, "value", host)?;
                self.write_stream_pipe_chunk(output, chunk, host)
            }
            PipeStep::SourceClosed => {
                self.promises.pipes[index].source_closed = true;
                if self.promises.pipes[index].read.is_some() { Ok(()) } else { self.request_pipe_shutdown(output, Shutdown::Close, None, host) }
            }
            PipeStep::SinkClosed => self.refuse_closed_pipe_destination(output, host),
            PipeStep::Write | PipeStep::Signal | PipeStep::Close | PipeStep::Abort | PipeStep::Cancel => Ok(()),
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

    fn run(runtime: &mut Runtime, source: &str) {
        runtime.begin_job();
        runtime.execute(source, &mut NoHost).unwrap();
        let diagnostics = runtime.microtask_checkpoint(&mut NoHost).unwrap();
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
    }

    #[test]
    fn stream_piping_obeys_backpressure_and_releases_both_locks() {
        let mut runtime = Runtime::for_test();
        run(&mut runtime, r#"
            var requested=0, event=[], resume, completed=false;
            var source=new ReadableStream({pull(c){
                c.enqueue(++requested);
                if(requested===3)c.close();
            }}, {highWaterMark:0});
            var destination=new WritableStream({
                write(value){
                    event.push(value);
                    if(value===1)return new Promise(function(ok){resume=ok;});
                },
                close(){event.push('closed');}
            }, {highWaterMark:2});
            source.pipeTo(destination).then(function(){completed=true;});
            if(!source.locked||!destination.locked)throw 'locks were not acquired';
        "#);
        run(&mut runtime, r#"
            if(requested!==2||event.join()!=='1'||!source.locked||!destination.locked||completed)
                throw 'backpressure did not admit exactly two writes';
            resume();
        "#);
        run(&mut runtime, r#"
            if(requested!==3||event.join()!=='1,2,3,closed'||!completed||source.locked||destination.locked)
                throw 'missing terminal chunk, close, or unlock';
        "#);
    }

    #[test]
    fn stream_piping_preserves_reasons_and_prevent_flags() {
        let mut runtime = Runtime::for_test();
        run(&mut runtime, r#"
            var reason={}, fwd, back, first, second, canceled=0, aborted=0;
            var broken=new ReadableStream({start(c){c.error(reason);}});
            var sink=new WritableStream({abort(e){aborted++; fwd=e;}});
            broken.pipeTo(sink,{preventAbort:true}).catch(function(e){first=e;});
            var source=new ReadableStream({start(c){c.enqueue(7);},cancel(e){canceled++;back=e;}});
            var bad=new WritableStream({write(){throw reason;}});
            source.pipeTo(bad).catch(function(e){second=e;});
        "#);
        run(&mut runtime, r#"
            if(aborted||fwd!==undefined||first!==reason||second!==reason||canceled!==1||back!==reason)
                throw 'changed error or prevent flag';
            if(broken.locked||sink.locked||source.locked||bad.locked)throw 'failed locks leaked';
            var events=[], returned=new ReadableStream();
            var noClose=new WritableStream({close(){events.push('closed');}});
            var empty=new ReadableStream({start(c){c.close();}});
            var result=empty.pipeThrough({
                get writable(){events.push('writable');return noClose;},
                get readable(){events.push('readable');return returned;}
            }, {preventClose:true});
            if(result!==returned||events.join()!=='readable,writable')throw 'pipeThrough conversion';
        "#);
        run(&mut runtime, r#"
            if(noClose.locked||empty.locked||events.join()!=='readable,writable')throw 'preventClose';
            noClose.close();
        "#);
        run(&mut runtime, "if(events.join()!=='readable,writable,closed')throw 'sink was not writable after pipe';");
    }

    #[test]
    fn stream_piping_prioritizes_stored_sink_failure_over_already_closed_source() {
        let mut runtime = Runtime::for_test();
        run(&mut runtime, r#"
            var reason={}, observed, fulfilled=false;
            var failed=new WritableStream({start(c){c.error(reason);}});
            var closed=new ReadableStream({start(c){c.close();}});
        "#);
        run(&mut runtime, r#"
            closed.pipeTo(failed,{preventClose:true}).then(
                function(){fulfilled=true;},function(e){observed=e;}
            );
        "#);
        run(&mut runtime, r#"
            if(fulfilled||observed!==reason||closed.locked||failed.locked)
                throw 'closed source hid existing sink error';
        "#);
    }

    #[test]
    fn stream_piping_marks_body_disturbed_and_refuses_already_closing_sink_before_read() {
        let mut runtime = Runtime::for_test();
        run(&mut runtime, r#"
            var recv, error, completeClose;
            var resp=new Response('ok'), source=resp.body;
            var destination=new WritableStream({close(){return new Promise(function(r){completeClose=r;});}});
            destination.close();
            source.pipeTo(destination,{preventCancel:true}).catch(function(e){error=e;});
            if(!resp.bodyUsed)throw 'pipe did not disturb the body';
        "#);
        run(&mut runtime, r#"
            if(error.name!=='TypeError'||source.locked||destination.locked)throw 'closing check or release';
            var r=source.getReader();
            r.read().then(function(step){recv=step.value;});
            completeClose();
        "#);
        run(&mut runtime, "if(recv.length!==2||recv[0]!==111||recv[1]!==107)throw 'pipe disturbed by consuming bytes';");
    }

    #[test]
    fn stream_piping_retirement_unlinks_pending_write_observers() {
        let mut runtime = Runtime::for_test();
        run(&mut runtime, r#"
            var source=new ReadableStream({start(c){c.enqueue(9);}});
            var destination=new WritableStream({
                write(){return new Promise(function(){});}
            });
            source.pipeTo(destination);
        "#);
        let pipe = &runtime.promises.pipes[0];
        assert_eq!(pipe.writes, 1);
        let observed = pipe.observers.clone();
        assert!(observed.iter().all(|&id| runtime.stream_promise_pending(id)
            && runtime.objects[id].promise.as_ref().unwrap().reachability_cost() > 1));
        runtime.retire_stream_pipes();
        let pending: Vec<_> = observed.into_iter().filter(|&id| runtime.stream_promise_pending(id)).collect();
        assert!(!pending.is_empty(), "retirement settled the underlying write");
        assert!(pending.iter().all(|&id|
            runtime.objects[id].promise.as_ref().unwrap().reachability_cost() == 1));
    }

    #[test]
    fn stream_piping_cancels_pending_demand_on_fatal_retirement() {
        let mut runtime = Runtime::for_capacity_test();
        run(&mut runtime, r#"
            var saved, calls=0;
            var source=new ReadableStream({start(c){saved=c;}},{highWaterMark:0});
            var destination=new WritableStream({write(){calls++;}});
            var pending=source.pipeTo(destination);
        "#);
        assert_eq!(runtime.promises.pipes.len(), 1);
        runtime.cancel_microtasks();
        assert!(runtime.promises.pipes.is_empty());
        run(&mut runtime, r#"
            if(source.locked||destination.locked)throw 'retired pipe held locks';
            saved.enqueue(11);
            pending.catch(function(){});
            var r=source.getReader();
            r.read().then(function(step){if(step.value===11)calls+=10;});
        "#);
        run(&mut runtime, "if(calls!==10)throw 'retired pipe read or wrote stale work';");
    }
}
