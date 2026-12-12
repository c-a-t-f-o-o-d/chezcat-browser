//! Native default-controller tee for script-produced readable streams.
//! https://streams.spec.whatwg.org/#readable-stream-default-tee
use super::*;
use std::mem::size_of;

#[derive(Clone, Copy)]
pub(in super::super) enum TeeStep {
    Start,
    SourceClosed,
    Read,
    Cancel,
}

pub(super) struct Tee {
    branches: [usize; 2],
    cancel: usize,
    closed: Option<usize>,
    read: Option<usize>,
    cancel_source: Option<usize>,
    reasons: [Option<Value>; 2],
    reading: bool,
    caller: Option<u32>,
    windows: [Option<u32>; 2],
    index: usize,
    next_retiring: Option<usize>,
}

impl Tee {
    pub(super) fn reachability_edges(&self, add: &mut impl FnMut(Edge)) {
        for object in self.branches.into_iter().chain([self.cancel])
            .chain(self.closed).chain(self.read).chain(self.cancel_source)
        {
            add(Edge::Object(object));
        }
        for reason in self.reasons.iter().flatten() {
            Edge::value(reason, add);
        }
    }
}

impl Runtime {
    fn default_tee(&self, reader: usize) -> Option<&Tee> {
        self.objects[reader].fetch_body_stream.as_ref()?.2.as_deref()
    }

    fn default_tee_mut(&mut self, reader: usize) -> Option<&mut Tee> {
        self.objects[reader].fetch_body_stream.as_mut()?.2.as_deref_mut()
    }

    pub(super) fn start_default_stream_tee(
        &mut self, this: &Value, host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let source = self.checked_reader_stream(this, host)?;
        if !matches!(self.body_handle(source), Some(Handle::ScriptStream { .. })) {
            return Err(type_error("Readable byte stream tee is not supported."));
        }
        let caller = self.native_access_caller
            .unwrap_or_else(|| self.browser_global.map(|(window, _)| window));
        if let Some(caller) = caller {
            host.validate_fetch_request_owner(caller).map_err(Fault::new)?;
        }
        let source_window = self.stream_endpoint_child_window(source)?;
        if source_window.is_some_and(|window| !host.child_window_document_active(window)) {
            return Err(type_error("ReadableStream tee requires an active source document."));
        }
        let marker = self.transient_marker();
        let result = self.prepare_stream_iteration(|runtime| {
            let first = runtime.allocate_default_tee_branch()?;
            let second = runtime.allocate_default_tee_branch()?;
            let branch_window = runtime.stream_endpoint_child_window(first)?;
            if branch_window.is_some_and(|window| !host.child_window_document_active(window)) {
                return Err(type_error("ReadableStream tee requires an active branch document."));
            }
            let output = runtime.array_from_values(&[Value::Object(first), Value::Object(second)])?;
            runtime.push_transient_value(&output)?;
            let cancel = runtime.new_stream_reader_promise(false)?;
            runtime.push_transient_value(&Value::Object(cancel))?;
            let available = runtime.limits.heap.retained_values.saturating_sub(runtime.value_bytes);
            let growth = limits::prepare_retained_growth(&runtime.promises.tees, 1, available)?;
            let bytes = size_of::<Tee>() + growth.added;
            runtime.fetch_body_room(bytes)?;
            let slots = if growth.added == 0 { 1 } else { runtime.promises.tees.len() + 1 };
            runtime.work(size_of::<Tee>().saturating_add(slots.saturating_mul(size_of::<usize>())))?;
            runtime.value_bytes += bytes;
            let realm = runtime.objects[source].realm;
            let Value::Object(reader) = runtime.with_intrinsic_realm(realm, |runtime| {
                let prototype = runtime.stream_reader_prototype(false);
                runtime.acquire_programmable_reader(source, false, prototype)
            })? else { unreachable!() };
            let Some(Handle::Reader { closed, .. }) = runtime.body_handle(reader) else { unreachable!() };
            let pending = runtime.stream_promise_pending(closed);
            let failed = runtime.stream_promise_rejected(closed).then_some(closed);
            let admission = (|| {
                if pending {
                    runtime.observe_stream_iteration(closed, reader, IterationReaction::Tee(TeeStep::SourceClosed))?;
                }
                // An observer on the fresh pending Promise rolls back with it.
                // Admit one job, then commit without another fallible operation.
                runtime.enqueue_readable_tee_start(reader, failed)
            })();
            if let Err(fault) = admission {
                runtime.detach_private_stream_reader(reader);
                return Err(fault);
            }
            let index = runtime.promises.tees.len();
            growth.commit(&mut runtime.promises.tees);
            runtime.promises.tees.push(reader);
            runtime.objects[reader].fetch_body_stream.as_mut().unwrap().2 = Some(Box::new(Tee {
                branches: [first, second], cancel, closed: pending.then_some(closed),
                read: None, cancel_source: None,
                reasons: [None, None], reading: false, caller,
                windows: [source_window, branch_window], index, next_retiring: None,
            }));
            runtime.attach_default_tee_branch(first, reader, 0);
            runtime.attach_default_tee_branch(second, reader, 1);
            Ok(output)
        });
        self.restore_transient_marker(marker);
        result
    }

    pub(super) fn validate_default_stream_tee(&mut self, reader: usize, host: &dyn Host) -> bool {
        let Some(tee) = self.default_tee(reader) else { return false };
        if tee.windows.into_iter().flatten().any(|window| !host.child_window_document_active(window))
            || tee.caller.is_some_and(|caller| host.validate_fetch_request_owner(caller).is_err())
        {
            self.abandon_default_stream_tee(reader);
            return false;
        }
        true
    }

    pub(super) fn pull_default_stream_tee(&mut self, reader: usize, host: &mut dyn Host) -> Result<(), Fault> {
        if !self.validate_default_stream_tee(reader, host) {
            return Ok(());
        }
        if let Err(fault) = self.check_native_call_stack("ReadableStream tee pull") {
            self.abandon_default_stream_tee(reader);
            return Err(fault);
        }
        let tee = self.default_tee_mut(reader).unwrap();
        if tee.reading || tee.reasons.iter().all(Option::is_some) {
            return Ok(());
        }
        tee.reading = true;
        let caller = tee.caller;
        let realm = self.objects[reader].realm;
        let previous = self.native_access_caller.replace(caller);
        self.call_depth += 1;
        let result = (|| {
            let Value::Object(read) = self.with_intrinsic_realm(realm, |runtime| {
                runtime.fetch_body_stream_builtin(Op::ReadInternal, &[], Value::Object(reader), host)
            })? else { unreachable!() };
            if self.validate_default_stream_tee(reader, host) {
                let tee = self.default_tee_mut(reader).unwrap();
                tee.read = Some(read);
                self.mark_stream_closed_handled(read);
                self.observe_stream_iteration(read, reader, IterationReaction::Tee(TeeStep::Read))?;
            }
            Ok(())
        })();
        self.call_depth -= 1;
        self.native_access_caller = previous;
        if result.is_err() {
            self.abandon_default_stream_tee(reader);
        }
        result
    }

    pub(super) fn cancel_default_tee_branch(
        &mut self, reader: usize, branch: usize, reason: Value, host: &mut dyn Host,
    ) -> Result<Option<usize>, Fault> {
        if !self.validate_default_stream_tee(reader, host) {
            return Ok(None);
        }
        let cancel = self.default_tee(reader).unwrap().cancel;
        let result = (|| {
            self.fetch_body_room(reason.bytes())?;
            self.work(reason.bytes())?;
            self.value_bytes += reason.bytes();
            let tee = self.default_tee_mut(reader).unwrap();
            tee.reasons[branch] = Some(reason);
            if tee.reasons.iter().any(Option::is_none) {
                return Ok(Some(cancel));
            }
            // Move the already charged values. The reason array admits its
            // own copies while the originals still count against the budget.
            let values = tee.reasons.each_mut().map(|slot| slot.replace(Value::Undefined).unwrap());
            let values_bytes = values.iter().map(Value::bytes).sum::<usize>();
            let caller = tee.caller;
            let read = tee.read.take();
            let closed = tee.closed.take();
            for promise in [closed, read].into_iter().flatten() {
                self.unlink_stream_native_observer(promise, reader);
            }
            let pair = (|| {
                self.check_native_call_stack("ReadableStream tee cancellation")?;
                for value in &values {
                    self.push_transient_value(value)?;
                }
                self.prepare_fetch_values(|runtime| runtime.array_from_values(&values))
            })();
            drop(values);
            self.value_bytes -= values_bytes;
            let pair = pair?;
            self.push_transient_value(&pair)?;
            let previous = self.native_access_caller.replace(caller);
            let realm = self.objects[reader].realm;
            self.call_depth += 1;
            let outcome = self.with_intrinsic_realm(realm, |runtime| {
                runtime.fetch_body_stream_builtin(Op::CancelReader, &[pair], Value::Object(reader), host)
            });
            self.call_depth -= 1;
            self.native_access_caller = previous;
            let Value::Object(outcome) = outcome? else { unreachable!() };
            self.mark_stream_closed_handled(outcome);
            if !self.validate_default_stream_tee(reader, host) {
                return Ok(None);
            }
            let tee = self.default_tee_mut(reader).unwrap();
            tee.cancel_source = Some(outcome);
            self.observe_stream_iteration(outcome, reader, IterationReaction::Tee(TeeStep::Cancel))?;
            Ok(Some(cancel))
        })();
        if result.is_err() {
            self.abandon_default_stream_tee(reader);
        }
        result
    }

    fn detach_default_stream_tee(&mut self, reader: usize) -> Option<Box<Tee>> {
        let tee = self.objects[reader].fetch_body_stream.as_mut()?.2.take()?;
        self.value_bytes -= size_of::<Tee>() + tee.reasons.iter().flatten().map(Value::bytes).sum::<usize>();
        debug_assert_eq!(self.promises.tees[tee.index], reader);
        self.promises.tees.swap_remove(tee.index);
        if let Some(&moved) = self.promises.tees.get(tee.index) {
            self.default_tee_mut(moved).unwrap().index = tee.index;
        }
        if self.promises.tees.is_empty() {
            self.value_bytes -= self.promises.tees.capacity() * size_of::<usize>();
            self.promises.tees = Vec::new();
        }
        for promise in [tee.closed, tee.read, tee.cancel_source].into_iter().flatten() {
            self.unlink_stream_native_observer(promise, reader);
        }
        for branch in tee.branches {
            self.clear_default_tee_branch(branch);
        }
        Some(tee)
    }

    fn abandon_default_stream_tee(&mut self, reader: usize) {
        let mut pending = Some(reader);
        while let Some(reader) = pending {
            let Some(tee) = self.detach_default_stream_tee(reader) else { return };
            pending = tee.next_retiring;
            self.retire_abandoned_stream_promise(tee.cancel);
            for branch in tee.branches {
                if let Some(Handle::ScriptStream { reader: Some(consumer), .. }) = self.body_handle(branch) {
                    // Each branch has a single reader and every tee creates new
                    // branch identities. Use the dependent tees themselves as the
                    // retirement stack without allocating or invoking script.
                    if let Some(child) = self.default_tee_mut(consumer) {
                        child.next_retiring = pending;
                        pending = Some(consumer);
                    } else if let Some(Handle::Reader { iteration: Some(owner), .. }) = self.body_handle(consumer) {
                        if let Some(Handle::Iterator { active, .. }) = self.body_handle(owner) {
                            self.abandon_tee_stream_iterator(consumer, owner, active);
                        } else {
                            self.retire_stream_pipe(owner, true);
                        }
                    }
                }
                self.retire_default_branch(branch);
            }
            self.detach_private_stream_reader(reader);
            if let Some(Handle::Reader { closed, .. }) = self.body_handle(reader) {
                self.retire_abandoned_stream_promise(closed);
            }
        }
    }

    pub(in super::super) fn retire_transform_readable_consumers(&mut self, readable: usize) {
        let Some(Handle::ScriptStream { reader: Some(reader), .. }) = self.body_handle(readable) else { return };
        if self.default_tee(reader).is_some() {
            self.abandon_default_stream_tee(reader);
        } else if let Some(Handle::Reader { iteration: Some(owner), .. }) = self.body_handle(reader) {
            if let Some(Handle::Iterator { active, .. }) = self.body_handle(owner) {
                self.abandon_tee_stream_iterator(reader, owner, active);
            } else {
                self.retire_stream_pipe(owner, true);
            }
        }
    }

    pub(in super::super) fn retire_default_stream_tees(&mut self) {
        while let Some(&reader) = self.promises.tees.last() {
            self.abandon_default_stream_tee(reader);
        }
    }

    pub(in super::super) fn retire_inactive_default_stream_tees(&mut self, host: &dyn Host) -> Result<(), Fault> {
        self.work(self.promises.tees.len())?;
        for index in (0..self.promises.tees.len()).rev() {
            if let Some(&reader) = self.promises.tees.get(index) {
                self.validate_default_stream_tee(reader, host);
            }
        }
        Ok(())
    }

    pub(in super::super) fn run_stream_tee_reaction(
        &mut self, step: TeeStep, reader: usize, value: Value,
        rejection: Option<ClassicErrorVisibility>, host: &mut dyn Host,
    ) -> Result<(), Fault> {
        if !self.validate_default_stream_tee(reader, host) {
            return Ok(());
        }
        let caller = self.default_tee(reader).unwrap().caller;
        let previous = self.native_access_caller.replace(caller);
        let result = self.complete_default_stream_tee(step, reader, value, rejection, host);
        self.native_access_caller = previous;
        if result.is_err() {
            self.abandon_default_stream_tee(reader);
        }
        result
    }

    fn complete_default_stream_tee(
        &mut self, step: TeeStep, reader: usize, value: Value,
        rejection: Option<ClassicErrorVisibility>, host: &mut dyn Host,
    ) -> Result<(), Fault> {
        let tee = self.default_tee_mut(reader).unwrap();
        let cancel = tee.cancel;
        if matches!(step, TeeStep::Start) {
            let branches = tee.branches;
            for branch in branches {
                self.activate_default_tee_branch(branch);
            }
            return self.pull_default_stream_tee(reader, host);
        }
        if matches!(step, TeeStep::Cancel) {
            match rejection {
                Some(visibility) => self.reject_stream_promise(cancel, value, visibility)?,
                None => self.promise_settle(cancel, Value::Undefined, false)?,
            }
            self.detach_default_stream_tee(reader);
            return Ok(());
        }
        if tee.reasons.iter().all(Option::is_some) {
            return Ok(());
        }
        if matches!(step, TeeStep::SourceClosed) && rejection.is_none() {
            return Ok(());
        }
        let branches = tee.branches;
        let failure = rejection.map(|visibility| (&value, visibility));
        if failure.is_some() || self.read_property(&value, "done", host)?.truthy() {
            for (index, branch) in branches.into_iter().enumerate() {
                if !self.validate_default_stream_tee(reader, host) {
                    return Ok(());
                }
                if self.default_tee(reader).unwrap().reasons[index].is_none() {
                    self.finish_default_branch(branch, failure, host)?;
                }
            }
            if !self.validate_default_stream_tee(reader, host) {
                return Ok(());
            }
            self.promise_settle(cancel, Value::Undefined, false)?;
            self.detach_default_stream_tee(reader);
            return Ok(());
        }
        let chunk = self.read_property(&value, "value", host)?;
        for (index, branch) in branches.into_iter().enumerate() {
            // Resolving an author-facing branch read can call an inherited
            // `then` getter. Revalidate before exposing anything to its sibling.
            if !self.validate_default_stream_tee(reader, host) {
                return Ok(());
            }
            if self.default_tee(reader).unwrap().reasons[index].is_none() {
                self.enqueue_programmable_stream(branch, &chunk, host)?;
            }
        }
        if !self.validate_default_stream_tee(reader, host) {
            return Ok(());
        }
        let tee = self.default_tee_mut(reader).unwrap();
        tee.read = None;
        tee.reading = false;
        if branches.into_iter().any(|branch| self.default_tee_branch_needs_chunk(branch)) {
            self.pull_default_stream_tee(reader, host)?;
        }
        Ok(())
    }
}
