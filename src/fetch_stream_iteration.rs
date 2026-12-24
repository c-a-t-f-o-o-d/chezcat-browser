//! Internal async iterator binding for the native readable streams.
//! https://streams.spec.whatwg.org/#rs-asynciterator
use super::*;

#[derive(Clone)]
pub(in super::super) enum IterationReaction {
    Start {
        iterator: usize,
        caller: Option<u32>,
        returning: Option<Value>,
    },
    Read {
        iterator: usize,
        caller: Option<u32>,
    },
    Return(Value),
    Forward,
    Pipe(PipeStep, Option<usize>),
    Tee(TeeStep),
    Transform(super::super::writable_stream::TransformStage, usize),
    TransformCancel(usize),
}

impl IterationReaction {
    pub(in super::super) fn retained_bytes(&self) -> usize {
        match self {
            Self::Start { returning: Some(value), .. } | Self::Return(value) => value.bytes(),
            _ => 0,
        }
    }

    pub(in super::super) fn reachability_edges(&self, add: &mut impl FnMut(Edge)) {
        match self {
            Self::Start { iterator, returning, .. } => {
                add(Edge::Object(*iterator));
                if let Some(value) = returning {
                    Edge::value(value, add);
                }
            }
            Self::Read { iterator, .. } => add(Edge::Object(*iterator)),
            Self::Return(value) => Edge::value(value, add),
            Self::Pipe(_, Some(promise)) => add(Edge::Object(*promise)),
            Self::Transform(_, stream) | Self::TransformCancel(stream) => add(Edge::Object(*stream)),
            Self::Forward | Self::Pipe(_, None) | Self::Tee(_) => {}
        }
    }
}

impl Runtime {
    pub(super) fn initialize_stream_iteration(&mut self, stream: usize) -> Result<usize, Fault> {
        let values = self.native_function(Builtin::FetchBodyStream(Op::Values), "values")?;
        self.store_property(stream, "values".into(), values.clone(), Some((true, true, true)))?;
        let symbol = self.symbol_async_iterator.unwrap();
        self.store_symbol_property(stream, symbol, values, Some((false, true, true)))?;

        let base = self.new_object(None)?;
        let identity = self.native_function(
            Builtin::FetchBodyStream(Op::IteratorIdentity), "[Symbol.asyncIterator]",
        )?;
        self.store_symbol_property(base, symbol, identity, Some((false, true, true)))?;
        let prototype = self.new_object(None)?;
        self.objects[prototype].prototype = Some(Ordinary::Object(base));
        self.store_symbol_property(
            prototype, self.symbol_to_string_tag.unwrap(),
            Value::String("ReadableStream AsyncIterator".into()), Some((false, false, true)),
        )?;
        for (name, op) in [("next", Op::IteratorNext), ("return", Op::IteratorReturn)] {
            let method = self.native_function(Builtin::FetchBodyStream(op), name)?;
            self.store_property(prototype, name.into(), method, Some((true, true, true)))?;
        }
        Ok(prototype)
    }

    pub(super) fn create_stream_iterator(
        &mut self, this: &Value, args: &[Value], host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let stream = self.checked_reader_stream(this, host)?;
        let options = args.first().unwrap_or(&Value::Undefined);
        let prevent_cancel = match options {
            Value::Null | Value::Undefined => false,
            Value::Object(_) | Value::Function(_) | Value::Host(_) => {
                self.read_property(options, "preventCancel", host)?.truthy()
            }
            _ => return Err(type_error("ReadableStream iterator options must be a dictionary.")),
        };
        let prototype = self.fetch_body_stream_roots.async_iterator;
        self.prepare_fetch_values(|runtime| {
            let iterator = runtime.new_body_handle(Handle::Iterator {
                reader: None, active: None, ongoing: None, prevent_cancel, retired: false,
            }, prototype)?;
            let realm = runtime.objects[stream].realm;
            let reader = runtime.with_intrinsic_realm(realm, |runtime| {
                let prototype = runtime.stream_reader_prototype(false);
                runtime.acquire_stream_reader(stream, false, prototype, host)
            })?;
            let Value::Object(reader) = reader else { unreachable!() };
            let Handle::Reader { closed, iteration, .. } =
                &mut runtime.objects[reader].fetch_body_stream.as_mut().unwrap().0
            else { unreachable!() };
            *iteration = Some(iterator);
            let closed = *closed;
            runtime.mark_stream_closed_handled(closed);
            runtime.objects[iterator].fetch_body_stream.as_mut().unwrap().0 =
                Handle::Iterator { reader: Some(reader), active: None, ongoing: None, prevent_cancel, retired: false };
            Ok(Value::Object(iterator))
        })
    }

    pub(super) fn stream_iterate(
        &mut self, this: Value, op: Op, args: &[Value], host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let Value::Object(iterator) = this else {
            return self.rejected_native_operation(type_error("Expected a ReadableStream async iterator."));
        };
        let Some(Handle::Iterator { ongoing, .. }) = self.body_handle(iterator) else {
            return self.rejected_native_operation(type_error("Expected a ReadableStream async iterator."));
        };
        let caller = self.native_access_caller
            .unwrap_or_else(|| self.browser_global.map(|(window, _)| window));
        let returning = if matches!(op, Op::IteratorReturn) {
            Some(self.copy_value(args.first().unwrap_or(&Value::Undefined))?)
        } else {
            None
        };
        let previous = ongoing.filter(|&promise| self.stream_promise_pending(promise));
        let (output, returned) = self.prepare_stream_iteration(|runtime| {
            let output = runtime.new_stream_reader_promise(false)?;
            let returned = if let Some(value) = returning.as_ref() {
                let promise = runtime.new_stream_reader_promise(false)?;
                let value = runtime.copy_value(value)?;
                runtime.observe_stream_iteration(output, promise, IterationReaction::Return(value))?;
                promise
            } else {
                output
            };
            if let Some(previous) = previous {
                let returning = returning.as_ref().map(|value| runtime.copy_value(value)).transpose()?;
                // Attaching to the prior pending Promise is the final admission
                // step. Its queue is unchanged if reservation fails.
                runtime.observe_stream_iteration(
                    previous, output, IterationReaction::Start { iterator, caller, returning },
                )?;
            }
            Ok((output, returned))
        })?;
        // Live body service can settle other, public reads. Record this operation
        // before invoking anything that can call script or reenter the iterator.
        self.set_ongoing_stream_iteration(iterator, output);
        if previous.is_none() {
            if let Err(fault) = self.start_stream_iteration(iterator, caller, returning.as_ref(), output, host) {
                self.with_promise_exception(fault, |runtime, reason| {
                    runtime.promise_settle(output, reason, true)
                })?;
            }
        }
        Ok(Value::Object(returned))
    }

    fn set_ongoing_stream_iteration(&mut self, iterator: usize, promise: usize) {
        let Handle::Iterator { ongoing, .. } =
            &mut self.objects[iterator].fetch_body_stream.as_mut().unwrap().0
        else { unreachable!() };
        *ongoing = Some(promise);
    }

    fn start_stream_iteration(
        &mut self, iterator: usize, caller: Option<u32>, returning: Option<&Value>,
        output: usize, host: &mut dyn Host,
    ) -> Result<(), Fault> {
        let Handle::Iterator { reader, active, prevent_cancel, .. } =
            &mut self.objects[iterator].fetch_body_stream.as_mut().unwrap().0
        else { unreachable!() };
        let (reader, prevent_cancel) = (*reader, *prevent_cancel);
        *active = reader.map(|_| output);
        let previous = self.native_access_caller.replace(caller);
        let result = (|| {
            let Some(reader) = reader else {
                return if returning.is_some() {
                    self.promise_settle(output, Value::Undefined, false)
                } else {
                    let result = self.new_body_read_result(Value::Undefined, true)?;
                    self.resolve_promise(output, result, host)
                };
            };
            if let Some(reason) = returning {
                let result = if prevent_cancel {
                    None
                } else {
                    Some(self.fetch_body_stream_builtin(
                        Op::CancelReader, std::slice::from_ref(reason), Value::Object(reader), host,
                    )?)
                };
                if self.stream_iterator_is_retired(iterator) {
                    if let Some(Value::Object(promise)) = result {
                        self.mark_stream_closed_handled(promise);
                    }
                    self.retire_tee_iterator_chain(iterator, output);
                    return Ok(());
                }
                self.release_stream_iterator_reader(iterator, reader, host)?;
                if let Some(Value::Object(promise)) = result {
                    return self.forward_stream_cancellation(promise, output);
                }
                return self.promise_settle(output, Value::Undefined, false);
            }
            let realm = self.objects[reader].realm;
            let read = self.with_intrinsic_realm(realm, |runtime| {
                runtime.fetch_body_stream_builtin(Op::ReadInternal, &[], Value::Object(reader), host)
            })?;
            let Value::Object(read) = read else { unreachable!() };
            if self.stream_iterator_is_retired(iterator) {
                self.retire_tee_iterator_chain(iterator, output);
                return Ok(());
            }
            self.observe_stream_iteration(read, output, IterationReaction::Read { iterator, caller })
        })();
        self.native_access_caller = previous;
        if result.is_err() {
            if let Some(reader) = reader {
                self.detach_retired_iteration_reader(reader);
            }
        }
        result
    }

    fn release_stream_iterator_reader(
        &mut self, iterator: usize, reader: usize, host: &mut dyn Host,
    ) -> Result<(), Fault> {
        self.fetch_body_stream_builtin(Op::Release, &[], Value::Object(reader), host)?;
        let Handle::Iterator { reader, active, .. } =
            &mut self.objects[iterator].fetch_body_stream.as_mut().unwrap().0
        else { unreachable!() };
        *reader = None;
        *active = None;
        Ok(())
    }

    // A retired private reader has no author-visible closed Promise. Unlink
    // the exact lock without allocating or running code in a retired realm.
    pub(in super::super) fn detach_retired_iteration_reader(&mut self, reader: usize) {
        if matches!(self.body_handle(reader), Some(Handle::Reader { iteration: Some(_), .. })) {
            self.detach_private_stream_reader(reader);
        }
    }

    pub(super) fn abandon_tee_stream_iterator(&mut self, reader: usize, iterator: usize, active: Option<usize>) {
        if let Some(outcome) = active {
            self.retire_tee_iterator_chain(iterator, outcome);
        }
        self.detach_retired_iteration_reader(reader);
        let Handle::Iterator { retired, .. } = &mut self.objects[iterator].fetch_body_stream.as_mut().unwrap().0
        else { unreachable!() };
        *retired = true;
    }

    fn stream_iterator_is_retired(&self, iterator: usize) -> bool {
        matches!(self.body_handle(iterator), Some(Handle::Iterator { retired: true, .. }))
    }

    pub(super) fn detach_private_stream_reader(&mut self, reader: usize) {
        let Some(Handle::Reader { stream: Some(stream), closed, byob, iteration }) =
            self.body_handle(reader)
        else { return };
        match self.body_handle(stream) {
            Some(Handle::Stream { owner, reader: Some(locked) }) if locked == reader => {
                self.objects[stream].fetch_body_stream.as_mut().unwrap().0 =
                    Handle::Stream { owner, reader: None };
                if let Some(Owner::Response(owner)) = owner {
                    if let Some(download) = self.buffered_body(Owner::Response(owner)).live()
                        .map(|branch| branch.download.clone())
                    {
                        self.discard_iteration_download_waiters(owner, &download);
                    }
                }
            }
            Some(Handle::ScriptStream { controller, reader: Some(locked) }) if locked == reader => {
                self.discard_programmable_stream_reads(stream, controller);
            }
            Some(Handle::BlobStream { source, reader: Some(locked) }) if locked == reader => {
                self.set_blob_stream_source(stream, source, None);
                self.retire_pending_blob_reads(reader);
            }
            _ => {}
        }
        self.objects[reader].fetch_body_stream.as_mut().unwrap().0 =
            Handle::Reader { stream: None, closed, byob, iteration: None };
        if let Some((iterator, Handle::Iterator { reader: Some(locked), prevent_cancel, retired, .. })) =
            iteration.and_then(|iterator| self.body_handle(iterator).map(|handle| (iterator, handle)))
        {
            if locked == reader {
                self.objects[iterator].fetch_body_stream.as_mut().unwrap().0 =
                    Handle::Iterator { reader: None, active: None, ongoing: None, prevent_cancel, retired };
            }
        }
    }

    pub(in super::super) fn detach_live_iteration_reader(&mut self, owner: usize) {
        if let Some(stream) = self.buffered_body(Owner::Response(owner)).stream {
            if let Some(Handle::Stream { reader: Some(reader), .. }) = self.body_handle(stream) {
                self.detach_retired_iteration_reader(reader);
            }
        }
    }

    pub(in super::super) fn retire_pending_stream_iterations(&mut self) {
        for slot in 0..self.objects.len() {
            let iterator = self.objects.handle_at(slot);
            self.retire_transform_stream(iterator);
            self.retire_writable_sink(iterator);
            if let Some(Handle::ScriptStream { reader, .. }) = self.body_handle(iterator) {
                self.retire_programmable_stream_work(iterator, reader);
            }
            if let Some(Handle::Iterator { reader: Some(reader), ongoing: Some(promise), .. }) =
                self.body_handle(iterator)
            {
                if self.stream_promise_pending(promise) {
                    self.detach_retired_iteration_reader(reader);
                }
            }
        }
    }

    pub(in super::super) fn run_stream_iteration_reaction(
        &mut self, action: IterationReaction, output: usize, value: Value,
        rejection: Option<ClassicErrorVisibility>, host: &mut dyn Host,
    ) -> Result<(), Fault> {
        let result = match action {
            IterationReaction::Pipe(..) | IterationReaction::Tee(_) => {
                unreachable!("Native stream jobs are dispatched separately.")
            }
            IterationReaction::Transform(stage, stream) => {
                return self.continue_transform_stream(stream, stage, output, value, rejection, host);
            }
            IterationReaction::TransformCancel(stream) => {
                return self.finish_transform_readable_cancel(stream, output, value, rejection, host);
            }
            IterationReaction::Start { iterator, caller, returning } => {
                if self.stream_iterator_is_retired(iterator) {
                    self.retire_tee_iterator_chain(iterator, output);
                    return Ok(());
                }
                return self.start_stream_iteration(iterator, caller, returning.as_ref(), output, host);
            }
            IterationReaction::Forward => {
                return match rejection {
                    Some(source) => Err(Fault::thrown(value).through_classic_source(source)),
                    None => self.promise_settle(output, Value::Undefined, false),
                };
            }
            IterationReaction::Return(result) => {
                if let Some(source) = rejection {
                    return Err(Fault::thrown(value).through_classic_source(source));
                }
                self.new_body_read_result(result, true)?
            }
            IterationReaction::Read { iterator, caller } => {
                if self.stream_iterator_is_retired(iterator) {
                    self.retire_tee_iterator_chain(iterator, output);
                    return Ok(());
                }
                let Some(Handle::Iterator { reader: Some(reader), .. }) = self.body_handle(iterator)
                else { return Err(Fault::new("Missing active readable stream reader.")) };
                let done = rejection.is_some() || self.read_property(&value, "done", host)?.truthy();
                if done {
                    let previous = self.native_access_caller.replace(caller);
                    let result = self.release_stream_iterator_reader(iterator, reader, host);
                    self.native_access_caller = previous;
                    if result.is_err() {
                        self.detach_retired_iteration_reader(reader);
                    }
                    result?;
                }
                if let Some(source) = rejection {
                    return Err(Fault::thrown(value).through_classic_source(source));
                }
                let value = self.read_property(&value, "value", host)?;
                self.new_body_read_result(value, done)?
            }
        };
        self.resolve_promise(output, result, host)
    }
}
