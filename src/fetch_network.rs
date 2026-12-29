//! Native Fetch response bytes retained by a document and its Body branches.
use super::*;
use super::blob_stream::PullInto;
use super::fetch_body::BodyValueKind;
use super::function_reachability::Edge;
use crate::script_request_core::BodySnapshot;
use crate::script_storage::Lease;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

#[derive(Clone)]
pub(crate) struct Download(Rc<RefCell<Feed>>);

pub(crate) enum FetchAbortTarget {
    Response(NativePromise),
    Body(Download),
}

struct Feed {
    received: Option<Rc<BodySnapshot>>,
    state: DownloadState,
    waiters: VecDeque<Waiter>,
    branches: usize,
    storage: Lease,
}

#[derive(Clone, Copy)]
pub(super) enum WaitKind {
    Read,
    InternalRead,
    ReadInto,
    Closed,
    Consume(Consumption),
    Cancel,
}

#[derive(Clone, Copy)]
pub(super) enum Consumption {
    Regular(&'static str),
    Native(BodyValueKind),
}

pub(super) struct Waiter {
    pub(super) owner: usize,
    pub(super) promise: usize,
    pub(super) kind: WaitKind,
    into: Option<PullInto>,
}

impl Waiter {
    pub(super) fn new(owner: usize, promise: usize, kind: WaitKind) -> Self {
        Self { owner, promise, kind, into: None }
    }

    fn discard_transfer(&mut self, runtime: &mut Runtime) {
        if let Some(into) = self.into.take() {
            into.discard(runtime);
        }
    }
}

#[derive(Clone)]
pub(super) enum DownloadState {
    Receiving,
    Closed,
    Failed(Rc<Value>),
    Refused,
}

#[derive(Clone, Copy)]
enum PullEnd {
    Eof,
    Cancelled,
    Error(usize),
}

impl Download {
    pub(crate) fn new(storage: Lease) -> Self {
        Self(Rc::new(RefCell::new(Feed {
            received: None,
            state: DownloadState::Receiving,
            waiters: VecDeque::new(),
            branches: 1,
            storage,
        })))
    }

    pub(crate) fn retained_size() -> usize {
        std::mem::size_of::<RefCell<Feed>>() + 2 * std::mem::size_of::<usize>()
    }

    /// Drop the previous cumulative snapshot as soon as the newer snapshot
    /// is accepted. A branch keeps its own cursor into the common prefix.
    pub(crate) fn receive(&self, bytes: BodySnapshot, done: bool) -> bool {
        let mut feed = self.0.borrow_mut();
        if !matches!(feed.state, DownloadState::Receiving)
            || feed.received.as_ref().is_some_and(|old| old.bytes().len() > bytes.bytes().len())
        {
            return false;
        }
        feed.received = Some(Rc::new(bytes));
        if done {
            feed.state = DownloadState::Closed;
        }
        true
    }

    pub(crate) fn fail(&self, reason: Value, limit: usize) -> Result<(), String> {
        let mut feed = self.0.borrow_mut();
        if matches!(feed.state, DownloadState::Receiving) {
            feed.received = None;
            feed.state = DownloadState::Refused;
            let retained = reason.bytes().checked_add(
                std::mem::size_of::<Value>() + 2 * std::mem::size_of::<usize>()
            ).ok_or("Fetch body rejection storage overflow.")?;
            feed.storage.replace(0, retained, limit)?;
            feed.state = DownloadState::Failed(Rc::new(reason));
        }
        Ok(())
    }

    pub(super) fn snapshot(&self) -> (DownloadState, Option<Rc<BodySnapshot>>) {
        let feed = self.0.borrow();
        (feed.state.clone(), feed.received.clone())
    }

    pub(crate) fn refuse(&self) {
        let mut feed = self.0.borrow_mut();
        if matches!(feed.state, DownloadState::Receiving | DownloadState::Closed) {
            feed.state = DownloadState::Refused;
            feed.received = None;
        }
    }

    pub(crate) fn is_same(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }

    pub(super) fn attach_branch(&self) {
        // Each attached branch owns a distinct, bounded Response identity.
        self.0.borrow_mut().branches += 1;
    }

    fn detach_branch(&self) -> bool {
        let mut feed = self.0.borrow_mut();
        feed.branches -= 1;
        if feed.branches != 0 {
            return false;
        }
        feed.received = None;
        let receiving = matches!(feed.state, DownloadState::Receiving);
        if receiving {
            feed.state = DownloadState::Closed;
        }
        receiving
    }

    pub(super) fn add_waiter(&self, waiter: Waiter, limit: usize) -> Result<(), String> {
        self.admit_waiter(limit, || waiter)
    }

    // Reserve the queue slot before the admission callback can transfer a view.
    fn admit_waiter(&self, limit: usize, admit: impl FnOnce() -> Waiter) -> Result<(), String> {
        let mut feed = self.0.borrow_mut();
        if feed.waiters.len() == feed.waiters.capacity() {
            let old = feed.waiters.capacity();
            let capacity = old.checked_add(old.max(1)).ok_or("Fetch body waiter capacity overflow.")?;
            let slot = std::mem::size_of::<Waiter>();
            let reserved = capacity.checked_mul(slot).ok_or("Fetch body waiter storage overflow.")?;
            feed.storage.replace(0, reserved, limit)?;
            let mut next = VecDeque::new();
            let reserve = next.try_reserve_exact(capacity).map_err(|_| "Could not reserve Fetch body waiters.".to_string())
                .and_then(|()| {
                    let actual = next.capacity().checked_mul(slot).ok_or("Fetch body waiter storage overflow.")?;
                    feed.storage.replace(reserved, actual, limit)
                });
            if let Err(error) = reserve {
                drop(next);
                feed.storage.replace(reserved, 0, usize::MAX).expect("reserved Fetch body waiter backing");
                return Err(error);
            }
            next.append(&mut feed.waiters);
            feed.waiters = next;
            feed.storage.replace(old * slot, 0, usize::MAX).expect("charged old Fetch body waiter backing");
        }
        feed.waiters.push_back(admit());
        Ok(())
    }

    pub(super) fn take_waiter(
        &self,
        mut ready: impl FnMut(&Waiter, &VecDeque<Waiter>, usize) -> Result<bool, Fault>,
    ) -> Result<Option<Waiter>, Fault> {
        let mut feed = self.0.borrow_mut();
        let mut index = None;
        for (position, waiter) in feed.waiters.iter().enumerate() {
            if ready(waiter, &feed.waiters, position)? {
                index = Some(position);
                break;
            }
        }
        let Some(index) = index else { return Ok(None); };
        let waiter = feed.waiters.remove(index).expect("checked Fetch body waiter position");
        Self::release_empty_waiters(&mut feed);
        Ok(Some(waiter))
    }

    fn release_empty_waiters(feed: &mut Feed) {
        if feed.waiters.is_empty() {
            let bytes = feed.waiters.capacity() * std::mem::size_of::<Waiter>();
            feed.waiters = VecDeque::new();
            feed.storage.replace(bytes, 0, usize::MAX).expect("charged Fetch body waiter backing");
        }
    }

    fn claim_terminal_pulls(
        &self, runtime: &mut Runtime, owner: usize,
    ) -> Result<(Vec<Waiter>, usize), Fault> {
        let mut feed = self.0.borrow_mut();
        let matches = |waiter: &Waiter| {
            waiter.owner == owner && matches!(waiter.kind, WaitKind::Closed | WaitKind::ReadInto)
        };
        let len = feed.waiters.len();
        runtime.work(len.saturating_mul(3))?;
        let count = feed.waiters.iter().filter(|waiter| matches(waiter)).count();
        let size = |count: usize| count.checked_mul(std::mem::size_of::<Waiter>())
            .ok_or_else(|| Fault::new("Fetch body settlement storage overflow."));
        runtime.fetch_body_room(size(count)?)?;
        let mut claimed = Vec::new();
        claimed.try_reserve_exact(count).map_err(|_| Fault::new("Could not reserve Fetch body settlement storage."))?;
        let bytes = size(claimed.capacity())?;
        runtime.fetch_body_room(bytes)?;
        runtime.value_bytes += bytes;
        for waiter in feed.waiters.iter().filter(|waiter| matches(waiter)) {
            if let Err(error) = runtime.push_transient_root(Edge::Object(waiter.promise)) {
                runtime.value_bytes -= bytes;
                return Err(error);
            }
        }
        for _ in 0..len {
            let waiter = feed.waiters.pop_front().unwrap();
            if matches(&waiter) {
                claimed.push(waiter);
            } else {
                feed.waiters.push_back(waiter);
            }
        }
        Self::release_empty_waiters(&mut feed);
        Ok((claimed, bytes))
    }

    pub(super) fn reachability_edges(&self, add: &mut impl FnMut(Edge)) {
        let feed = self.0.borrow();
        if let DownloadState::Failed(reason) = &feed.state {
            Edge::value(reason, add);
        }
        for waiter in &feed.waiters {
            add(Edge::Object(waiter.owner));
            add(Edge::Object(waiter.promise));
        }
    }

    fn pop_retired_waiter(&self) -> Option<Waiter> {
        let mut feed = self.0.borrow_mut();
        let waiter = feed.waiters.pop_back()?;
        Self::release_empty_waiters(&mut feed);
        Some(waiter)
    }
}

impl Runtime {
    pub(crate) fn deliver_live_download(&mut self, download: &Download, host: &mut dyn Host) -> Result<(), String> {
        let result = self.service_live_download(download, host);
        if result.is_err() {
            self.job_failed_fatally = true;
            self.cancel_microtasks();
        }
        result.map_err(|error| self.display_fault(error))
    }

    pub(crate) fn fail_live_download(
        &mut self,
        download: &Download,
        reason: Option<Value>,
        host: &mut dyn Host,
    ) -> Result<(), String> {
        let result = self.reject_live_download(download, reason, host);
        if result.is_err() {
            self.job_failed_fatally = true;
            self.cancel_microtasks();
        }
        result.map_err(|error| self.display_fault(error))
    }

    pub(super) fn reject_live_download(
        &mut self,
        download: &Download,
        reason: Option<Value>,
        host: &mut dyn Host,
    ) -> Result<(), Fault> {
        let reason = match reason {
            Some(reason) => Ok(reason),
            None => self.error_object("TypeError", Some("Fetch response body failed.".into())),
        };
        let result = reason.and_then(|reason| {
            download.fail(reason, self.limits.capacity.script_storage_bytes).map_err(Fault::new)
        });
        if result.is_err() {
            self.retire_live_download(download);
        }
        result?;
        self.service_live_download(download, host)
    }

    pub(crate) fn discard_live_download(&mut self, download: &Download) {
        download.refuse();
        while let Some(mut waiter) = download.pop_retired_waiter() {
            waiter.discard_transfer(self);
            if matches!(waiter.kind, WaitKind::InternalRead) {
                self.discard_internal_stream_result(waiter.promise);
                self.detach_live_iteration_reader(waiter.owner);
            }
        }
    }

    pub(super) fn retire_live_download(&mut self, download: &Download) {
        download.refuse();
        while let Some(waiter) = download.pop_retired_waiter() {
            self.retire_live_waiter(waiter);
        }
    }

    fn retire_live_waiter(&mut self, mut waiter: Waiter) {
        waiter.discard_transfer(self);
        if matches!(waiter.kind, WaitKind::InternalRead) {
            self.discard_internal_stream_result(waiter.promise);
            self.detach_live_iteration_reader(waiter.owner);
        }
        // A synchronous read still owns its unpublished promise. Let it
        // reclaim the arena tail after unwinding the servicing call.
        if self.defers_unpublished_native_rejection(waiter.promise) {
            return;
        }
        let realm = self.objects[waiter.owner].realm;
        let _ = self.with_intrinsic_realm(realm, |runtime| {
            if matches!(waiter.kind, WaitKind::Closed) {
                runtime.mark_stream_closed_handled(waiter.promise);
            }
            runtime.promise_settle_admitted(waiter.promise, Value::Undefined, true)
        });
    }

    pub(super) fn discard_iteration_download_waiters(&mut self, owner: usize, download: &Download) {
        while let Some(waiter) = download.take_waiter(|entry, _, _| {
            Ok(entry.owner == owner && matches!(entry.kind, WaitKind::InternalRead | WaitKind::Closed))
        }).expect("infallible iterator retirement predicate") {
            self.discard_internal_stream_result(waiter.promise);
        }
    }

    fn live_response_branch(&self, owner: usize) -> &super::fetch_body::LiveBranch {
        self.objects[owner].response.as_ref().unwrap().body.live().unwrap()
    }

    fn live_response_branch_mut(&mut self, owner: usize) -> &mut super::fetch_body::LiveBranch {
        self.objects[owner].response.as_mut().unwrap().body.live_mut().unwrap()
    }

    fn finish_live_branch(&mut self, owner: usize, host: &mut dyn Host) {
        let branch = self.live_response_branch_mut(owner);
        if branch.ended {
            return;
        }
        branch.ended = true;
        if branch.download.detach_branch() {
            host.retire_fetch_download(&branch.download);
        }
    }

    pub(super) fn finish_terminal_body_read(&mut self, owner: usize) {
        let branch = self.live_response_branch_mut(owner);
        if !std::mem::replace(&mut branch.ended, true) {
            let was_receiving = branch.download.detach_branch();
            debug_assert!(!was_receiving, "queued terminal reader held an active download");
        }
    }

    pub(super) fn prepare_terminal_body_value(
        &mut self, owner: usize, realm: Option<usize>, headers: usize, kind: BodyValueKind, host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let (state, data) = self.live_response_branch(owner).download.snapshot();
        match state {
            DownloadState::Closed => {
                let bytes = data.as_ref().map_or(&[][..], |snapshot| snapshot.bytes());
                self.create_rooted_body_value(realm, bytes, headers, kind, host)
            }
            DownloadState::Failed(reason) => Err(Fault::thrown(self.copy_value(&reason)?)),
            DownloadState::Refused => Err(Fault::thrown(Value::Undefined)),
            DownloadState::Receiving => Err(Fault::new("A terminal Fetch body task lost its stream state.")),
        }
    }

    pub(super) fn cancel_live_body(&mut self, owner: usize, host: &mut dyn Host) -> Result<Value, Fault> {
        let branch = self.live_response_branch(owner);
        if let Some(reason) = branch.read_error {
            return self.rejected_native_operation(Fault::thrown(Value::Object(reason)));
        }
        let ended = branch.ended;
        let (state, _) = branch.download.snapshot();
        if ended || matches!(state, DownloadState::Failed(_) | DownloadState::Refused) {
            self.live_response_branch_mut(owner).disturbed = true;
        }
        match state {
            _ if ended => self.resolved_native_operation(Ok(Value::Undefined), host),
            DownloadState::Failed(reason) => {
                let reason = self.copy_value(&reason)?;
                self.rejected_native_operation(Fault::thrown(reason))
            }
            DownloadState::Refused => self.rejected_native_operation(Fault::thrown(Value::Undefined)),
            _ => self.start_live_body_operation(owner, WaitKind::Cancel, host),
        }
    }

    pub(super) fn release_live_reader(&mut self, owner: usize, download: &Download) -> Result<(), Fault> {
        let mut reason = None;
        while let Some(waiter) = download.take_waiter(|waiter, _, _| {
            self.step()?;
            Ok(waiter.owner == owner && matches!(waiter.kind, WaitKind::Read | WaitKind::InternalRead | WaitKind::ReadInto | WaitKind::Closed))
        })? {
            let mut waiter = waiter;
            waiter.discard_transfer(self);
            if matches!(waiter.kind, WaitKind::Read | WaitKind::InternalRead | WaitKind::ReadInto) {
                let settlement = (|| {
                    if reason.is_none() {
                        reason = Some(self.error_object("TypeError", Some("ReadableStream reader lock was released.".into()))?);
                    }
                    self.promise_settle(waiter.promise, reason.clone().unwrap(), true)
                })();
                if let Err(error) = settlement {
                    self.retire_live_waiter(waiter);
                    return Err(error);
                }
            }
        }
        Ok(())
    }

    pub(super) fn start_live_body_operation(
        &mut self,
        owner: usize,
        kind: WaitKind,
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let download = self.live_response_branch(owner).download.clone();
        let (pending, promise) = self.new_unpublished_native_promise()?;
        let Value::Object(id) = &promise else { unreachable!(); };
        if matches!(kind, WaitKind::InternalRead) {
            self.mark_internal_stream_result(*id);
        }
        let marker = self.transient_marker();
        let admission = self.push_transient_value(&promise).and_then(|()| {
            download.add_waiter(Waiter::new(owner, *id, kind),
                self.limits.capacity.script_storage_bytes).map_err(Fault::new)
        });
        if let Err(error) = admission {
            self.restore_transient_marker(marker);
            self.discard_unpublished_native_promise(&pending);
            return Err(error);
        }
        self.live_response_branch_mut(owner).disturbed = true;
        if matches!(kind, WaitKind::Consume(_)) {
            self.objects[owner].response.as_mut().unwrap().body.internally_locked = true;
        }
        let cancelled = if matches!(kind, WaitKind::Cancel) {
            self.settle_live_pull_end(&download, owner, PullEnd::Cancelled, host, |_, _| Ok(()))
        } else {
            Ok(())
        };
        let result = match cancelled {
            Ok(()) => self.service_live_download(&download, host),
            Err(error) => {
                self.retire_live_download(&download);
                host.retire_fetch_download(&download);
                Err(error)
            }
        };
        if result.is_ok() {
            self.pin_exported_value(&promise);
        }
        self.restore_transient_marker(marker);
        result.map(|()| promise)
    }

    pub(super) fn start_live_body_pull(
        &mut self, owner: usize, view: binary_data::ReadIntoView, minimum: usize, host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let branch = self.live_response_branch(owner);
        if let Some(reason) = branch.read_error {
            return self.rejected_native_operation(Fault::thrown(Value::Object(reason)));
        }
        let download = branch.download.clone();
        if !branch.ended {
            match download.snapshot().0 {
                DownloadState::Failed(reason) => {
                    let reason = self.copy_value(&reason)?;
                    return self.rejected_native_operation(Fault::thrown(reason));
                }
                DownloadState::Refused => return self.rejected_native_operation(Fault::thrown(Value::Undefined)),
                _ => {}
            }
        }
        let (token, output) = self.new_unpublished_native_promise()?;
        let Value::Object(promise) = output else { unreachable!() };
        self.defer_unpublished_native_rejection(&token);
        let marker = self.transient_marker();
        let admitted = self.push_transient_value(&output).and_then(|()| {
            download.admit_waiter(self.limits.capacity.script_storage_bytes, || {
                let mut waiter = Waiter::new(owner, promise, WaitKind::ReadInto);
                waiter.into = Some(PullInto::take(self, view, minimum));
                waiter
            }).map_err(Fault::new)
        });
        if let Err(error) = admitted {
            self.discard_unpublished_native_promise(&token);
            self.restore_transient_marker(marker);
            return Err(error);
        }
        self.live_response_branch_mut(owner).disturbed = true;
        let result = self.service_live_download(&download, host)
            .and_then(|()| self.publish_deferred_native_rejection(&token));
        if result.is_ok() {
            self.pin_exported_value(&output);
        } else {
            self.retire_unpublished_native_promise(&token);
        }
        self.restore_transient_marker(marker);
        result.map(|()| output)
    }

    pub(super) fn service_live_download(
        &mut self,
        download: &Download,
        host: &mut dyn Host,
    ) -> Result<(), Fault> {
        let result = self.poll_live_download(download, host);
        if result.is_err() {
            self.retire_live_download(download);
            host.retire_fetch_download(download);
        }
        result
    }

    fn settle_live_pull_end(
        &mut self, download: &Download, owner: usize, end: PullEnd, host: &mut dyn Host,
        first: impl FnOnce(&mut Self, &mut dyn Host) -> Result<(), Fault>,
    ) -> Result<(), Fault> {
        let marker = self.transient_marker();
        let (mut claimed, retained) = match download.claim_terminal_pulls(self, owner) {
            Ok(claimed) => claimed,
            Err(error) => {
                self.restore_transient_marker(marker);
                return Err(error);
            }
        };
        let mut result = (|| {
            let settled = if let Some(index) = claimed.iter().position(|waiter| matches!(waiter.kind, WaitKind::Closed)) {
                let closed = claimed.remove(index);
                let settled = match end {
                    PullEnd::Error(reason) => {
                        self.mark_stream_closed_handled(closed.promise);
                        self.promise_settle(closed.promise, Value::Object(reason), true)
                    }
                    _ => self.promise_settle(closed.promise, Value::Undefined, false),
                };
                if settled.is_err() && self.stream_promise_pending(closed.promise) {
                    self.retire_live_waiter(closed);
                    return settled;
                }
                settled
            } else {
                Ok(())
            };
            if let PullEnd::Error(reason) = end {
                self.live_response_branch_mut(owner).read_error = Some(reason);
            }
            self.finish_live_branch(owner, host);
            settled?;
            first(self, host)
        })();
        for mut waiter in claimed {
            let marker = self.transient_marker();
            if result.is_ok() {
                let realm = self.objects[waiter.promise].realm;
                result = self.with_intrinsic_realm(realm, |runtime| match end {
                    PullEnd::Eof => waiter.into.take().unwrap().result(runtime, 0, true)
                        .and_then(|prepared| prepared.resolve(runtime, waiter.promise, host)),
                    PullEnd::Cancelled => {
                        waiter.discard_transfer(runtime);
                        runtime.new_body_read_result(Value::Undefined, true)
                            .and_then(|value| {
                                runtime.push_transient_value(&value)?;
                                runtime.resolve_stream_result(waiter.promise, value, host)
                            })
                    }
                    PullEnd::Error(reason) => runtime.promise_settle(waiter.promise, Value::Object(reason), true),
                });
            }
            if result.is_err() {
                self.retire_live_waiter(waiter);
            } else {
                waiter.discard_transfer(self);
            }
            self.restore_transient_marker(marker);
        }
        self.value_bytes -= retained;
        self.restore_transient_marker(marker);
        result
    }

    fn complete_live_pull(
        &mut self, download: &Download, owner: usize, promise: usize, mut into: PullInto,
        input: &[u8], terminal: bool, host: &mut dyn Host,
    ) -> Result<(), Fault> {
        let fill = into.fill_ready(self, input.len(), |runtime, copied, chunk| {
            runtime.work(chunk.len())?;
            chunk.copy_from_slice(&input[copied..copied + chunk.len()]);
            Ok(())
        });
        let (length, done) = match fill {
            Ok(range) => range,
            Err(error) => {
                into.discard(self);
                return self.with_promise_exception(error, |runtime, reason| {
                    let Value::Object(reason) = reason else { unreachable!("Native view error has an object reason") };
                    runtime.settle_live_pull_end(download, owner, PullEnd::Error(reason), host, |runtime, _| {
                        runtime.promise_settle(promise, Value::Object(reason), true)
                    })
                });
            }
        };
        let prepared = into.result(self, length, done)?;
        self.live_response_branch_mut(owner).cursor += length;
        if terminal && length == input.len() {
            let mut staged = Some(prepared);
            let result = self.settle_live_pull_end(download, owner, PullEnd::Eof, host, |runtime, host| {
                staged.take().unwrap().resolve(runtime, promise, host)
            });
            if let Some(prepared) = staged {
                prepared.discard(self);
            }
            result
        } else {
            prepared.resolve(self, promise, host)
        }
    }

    fn poll_live_download(
        &mut self,
        download: &Download,
        host: &mut dyn Host,
    ) -> Result<(), Fault> {
        loop {
            let (state, snapshot) = download.snapshot();
            let bytes = snapshot.as_deref().map_or(&[][..], BodySnapshot::bytes);
            let ready = download.take_waiter(|waiter, queued, position| {
                self.step()?;
                let branch = self.live_response_branch(waiter.owner);
                let (ended, cursor) = (branch.ended, branch.cursor);
                let closed = matches!(state, DownloadState::Closed);
                let failed = matches!(state, DownloadState::Failed(_) | DownloadState::Refused);
                if matches!(waiter.kind, WaitKind::Cancel) {
                    return Ok(closed || failed);
                }
                if let Some(into) = &waiter.into {
                    if ended || closed || failed {
                        return Ok(true);
                    }
                    if !into.minimum_ready(bytes.len().saturating_sub(cursor)) {
                        return Ok(false);
                    }
                    self.work(position)?;
                    return Ok(!queued.iter().take(position).any(|prior| {
                        prior.owner == waiter.owner && matches!(prior.kind, WaitKind::ReadInto)
                    }));
                }
                let eof = ended || (closed && cursor == bytes.len());
                if eof && !ended && matches!(waiter.kind, WaitKind::Closed) {
                    self.work(queued.len())?;
                    if queued.iter().any(|pending| pending.owner == waiter.owner && matches!(pending.kind, WaitKind::ReadInto)) {
                        return Ok(false);
                    }
                }
                Ok(eof || failed
                    || match waiter.kind {
                        WaitKind::Read | WaitKind::InternalRead => cursor < bytes.len(),
                        WaitKind::Closed => false,
                        WaitKind::Consume(_) => closed,
                        WaitKind::Cancel | WaitKind::ReadInto => unreachable!(),
                    })
            })?;
            let Some(mut waiter) = ready else { return Ok(()); };
            let realm = if matches!(waiter.kind, WaitKind::Read | WaitKind::InternalRead | WaitKind::ReadInto) {
                self.objects[waiter.promise].realm
            } else {
                self.objects[waiter.owner].realm
            };
            let marker = self.transient_marker();
            let settlement = self.with_intrinsic_realm(realm, |runtime| {
                runtime.push_transient_value(&Value::Object(waiter.owner))?;
                runtime.push_transient_value(&Value::Object(waiter.promise))?;
                let branch = runtime.live_response_branch(waiter.owner);
                if !branch.ended {
                    if let DownloadState::Failed(reason) = &state {
                        let reason = runtime.copy_value(reason)?;
                        if matches!(waiter.kind, WaitKind::Closed) {
                            runtime.mark_stream_closed_handled(waiter.promise);
                        }
                        return runtime.promise_settle(waiter.promise, reason, true);
                    }
                    if matches!(state, DownloadState::Refused) {
                        if matches!(waiter.kind, WaitKind::Closed) {
                            runtime.mark_stream_closed_handled(waiter.promise);
                        }
                        return runtime.promise_settle(waiter.promise, Value::Undefined, true);
                    }
                }
                let cursor = branch.cursor;
                let ended = branch.ended;
                if let Some(into) = waiter.into.take() {
                    if ended {
                        return into.result(runtime, 0, true)
                            .and_then(|prepared| prepared.resolve(runtime, waiter.promise, host));
                    }
                    return runtime.complete_live_pull(download, waiter.owner, waiter.promise, into,
                        &bytes[cursor..], matches!(state, DownloadState::Closed), host);
                }
                let (kind, read) = match waiter.kind {
                    WaitKind::Closed | WaitKind::Cancel => {
                        runtime.finish_live_branch(waiter.owner, host);
                        return runtime.promise_settle(waiter.promise, Value::Undefined, false);
                    }
                    WaitKind::Consume(kind) => (kind, false),
                    WaitKind::Read | WaitKind::InternalRead => (Consumption::Regular("bytes"), true),
                    WaitKind::ReadInto => unreachable!("BYOB waiter has transferred backing"),
                };
                let input = if read && ended { &[] } else if read { &bytes[cursor..] } else { bytes };
                let done = read && input.is_empty();
                if !done && matches!(kind, Consumption::Regular("arrayBuffer" | "bytes")) {
                    runtime.ensure_global_intrinsics("Uint8Array")?;
                }
                let (objects, properties, retained, binary) = (
                    runtime.objects.checkpoint(), runtime.properties, runtime.value_bytes, runtime.retained_binary,
                );
                let result = match kind {
                    Consumption::Native(kind) => {
                        let headers = runtime.objects[waiter.owner].response.as_ref().unwrap().headers;
                        runtime.create_rooted_body_value(realm, input, headers, kind, host)
                    }
                    Consumption::Regular(kind) => runtime.prepare_fetch_values(|runtime| {
                        let value = if done { Value::Undefined } else {
                            runtime.fetch_body_consume_bytes(input, realm, kind, host)?
                        };
                        let value = if read { runtime.new_body_read_result(value, done)? } else { value };
                        runtime.push_transient_value(&value)?;
                        Ok(value)
                    }),
                };
                if !read {
                    // A whole-body consumer owns the terminal branch even when
                    // its conversion rejects, for example on invalid JSON.
                    runtime.finish_live_branch(waiter.owner, host);
                }
                let value = match result {
                    Ok(value) => value,
                    Err(error) => return runtime.finish_async_result(waiter.promise, Err(error), host),
                };
                if read && !done {
                    let output_properties = runtime.properties - properties;
                    let output_retained = runtime.value_bytes - retained;
                    let output_binary = runtime.retained_binary - binary;
                    let close = (|| {
                        if matches!(state, DownloadState::Closed) {
                            let reader_closed = download.take_waiter(|entry, _, _| {
                                runtime.step()?;
                                Ok(entry.owner == waiter.owner && matches!(entry.kind, WaitKind::Closed))
                            })?;
                            runtime.finish_live_branch(waiter.owner, host);
                            if let Some(closed) = reader_closed {
                                if let Err(error) = runtime.promise_settle(closed.promise, Value::Undefined, false) {
                                    runtime.retire_live_waiter(closed);
                                    return Err(error);
                                }
                            }
                        }
                        Ok(())
                    })();
                    if let Err(error) = close {
                        // No author can have observed the read output. The close
                        // may have committed Promise state and reaction accounting.
                        runtime.objects.roll_back(&objects, &mut runtime.free_objects);
                        runtime.properties -= output_properties;
                        runtime.value_bytes -= output_retained;
                        runtime.retained_binary -= output_binary;
                        return Err(error);
                    }
                    runtime.live_response_branch_mut(waiter.owner).cursor = bytes.len();
                }
                runtime.resolve_stream_result(waiter.promise, value, host)
            });
            self.restore_transient_marker(marker);
            waiter.discard_transfer(self);
            if let Err(error) = settlement {
                self.retire_live_waiter(waiter);
                return Err(error);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, atomic::{AtomicUsize, Ordering}};

    #[test]
    fn window_fetch_waiter_growth_requires_room_for_both_allocations_and_recovers() {
        let used = Arc::new(AtomicUsize::new(0));
        let download = Download::new(Lease::empty(Arc::clone(&used)));
        let slot = std::mem::size_of::<Waiter>();
        download.add_waiter(Waiter::new(0, 1, WaitKind::Read), slot).unwrap();
        assert!(download.add_waiter(Waiter::new(0, 1, WaitKind::Read), 2 * slot).is_err());
        assert_eq!(download.0.borrow().waiters.len(), 1);
        assert_eq!(used.load(Ordering::Acquire), slot);
        download.add_waiter(Waiter::new(0, 1, WaitKind::Read), 3 * slot).unwrap();
        assert_eq!(used.load(Ordering::Acquire), 2 * slot);
        Runtime::for_test().discard_live_download(&download);
        assert_eq!(used.load(Ordering::Acquire), 0);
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

    #[test]
    fn window_fetch_live_byob_queue_refusal_and_retirement_preserve_buffer_ownership() {
        let mut runtime = Runtime::for_test();
        let input = runtime.execute("new Uint8Array(32);", &mut NoHost).unwrap();
        let view = runtime.read_into_view(&input).unwrap();
        let charge = runtime.retained_binary;
        let used = Arc::new(AtomicUsize::new(0));
        let download = Download::new(Lease::empty(Arc::clone(&used)));
        let mut admit = || {
            let mut waiter = Waiter::new(0, 0, WaitKind::ReadInto);
            waiter.into = Some(PullInto::take(&mut runtime, view, 1));
            waiter
        };
        assert!(download.admit_waiter(0, &mut admit).is_err());
        runtime.validate_read_into_view(view).unwrap();
        assert_eq!(runtime.retained_binary, charge);
        download.admit_waiter(std::mem::size_of::<Waiter>(), || {
            let mut waiter = Waiter::new(0, 0, WaitKind::ReadInto);
            waiter.into = Some(PullInto::take(&mut runtime, view, 1));
            waiter
        }).unwrap();
        assert!(runtime.validate_read_into_view(view).is_err());
        assert_eq!(runtime.retained_binary, charge);
        runtime.discard_live_download(&download);
        runtime.discard_live_download(&download);
        assert_eq!(runtime.retained_binary, charge - 32);
        assert_eq!(used.load(Ordering::Acquire), 0);
    }

    fn terminal_body(kind: &'static str) -> (Runtime, Download, Arc<AtomicUsize>, usize) {
        let mut runtime = Runtime::for_test();
        let Value::Object(owner) = runtime.execute("new Response(null)", &mut NoHost).unwrap()
            else { panic!("expected a native Response"); };
        runtime.ensure_global_intrinsics("Uint8Array").unwrap();
        let used = Arc::new(AtomicUsize::new(0));
        let download = Download::new(Lease::empty(Arc::clone(&used)));
        let response = crate::http::Response {
            document_timing: None, kind: crate::http::ResponseKind::Basic, hops: Vec::new(),
            url: crate::url::parse("http://fetch.test/").unwrap().0,
            redirected: false,
            fragment: None,
            status: 200,
            status_text: "OK".into(),
            encoded_body_bytes: 4,
            protocol: Some("HTTP/1.1"),
            request_is_post: false,
            cookie_same_site: true,
            headers: Vec::new(),
            body: b"data".to_vec(),
            events: Vec::new(),
        };
        let (reply, charge) = crate::script_request_core::Reply::finish(
            response,
            None, None, Arc::clone(&used), usize::MAX,
        ).unwrap();
        assert!(download.receive(reply.into_body_snapshot(charge, usize::MAX).unwrap(), true));
        runtime.objects[owner].response.as_mut().unwrap().body =
            super::super::fetch_body::BufferedBody::from_download(download.clone());
        let promise = runtime.new_stream_reader_promise(false).unwrap();
        download.add_waiter(
            Waiter::new(owner, promise, WaitKind::Consume(Consumption::Regular(kind))), usize::MAX,
        ).unwrap();
        (runtime, download, used, promise)
    }

    #[test]
    fn window_fetch_live_invalid_json_releases_terminal_snapshot() {
        let (mut runtime, download, used, promise) = terminal_body("json");
        runtime.service_live_download(&download, &mut NoHost).unwrap();
        runtime.define_global("bodyResult", Value::Object(promise)).unwrap();
        runtime.execute("var rejected = false; bodyResult.catch(function(error) { rejected = error instanceof SyntaxError; });",
            &mut NoHost).unwrap();
        runtime.microtask_checkpoint(&mut NoHost).unwrap();
        assert!(matches!(runtime.execute("rejected", &mut NoHost).unwrap(), Value::Bool(true)));
        assert_eq!(used.load(Ordering::Acquire), 0);
    }

    #[test]
    fn window_fetch_live_byte_conversion_refunds_unpublished_buffer_on_view_refusal() {
        let (mut runtime, download, used, promise) = terminal_body("bytes");
        let before = (runtime.objects.len(), runtime.retained_binary, runtime.value_bytes);
        // Admit the buffer identity and refuse the following TypedArray view.
        runtime.limits.heap.objects = before.0 + 1;
        assert!(runtime.service_live_download(&download, &mut NoHost).is_err());
        assert_eq!((runtime.objects.len(), runtime.retained_binary, runtime.value_bytes), before);
        assert!(!runtime.stream_promise_pending(promise));
        assert_eq!(used.load(Ordering::Acquire), 0);
    }

    #[test]
    fn window_fetch_live_byob_result_refusal_reclaims_unpublished_promise() {
        let (mut runtime, download, used, _) = terminal_body("bytes");
        let owner = download.take_waiter(|_, _, _| Ok(true)).unwrap().unwrap().owner;
        let input = runtime.execute("new Uint8Array(4)", &mut NoHost).unwrap();
        let view = runtime.read_into_view(&input).unwrap();
        let objects = runtime.objects.len();
        let binary = runtime.retained_binary;
        // Admit the read promise and transfer, then refuse the first result object.
        runtime.limits.heap.objects = objects + 1;
        assert!(runtime.start_live_body_pull(owner, view, 1, &mut NoHost).is_err());
        assert_eq!(runtime.objects.len(), objects);
        assert_eq!(runtime.retained_binary, binary - 4);
        assert!(runtime.validate_read_into_view(view).is_err());
        assert_eq!(used.load(Ordering::Acquire), 0);
    }
}
