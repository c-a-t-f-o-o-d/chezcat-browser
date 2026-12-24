//! Shared buffered Body support for native Request and Response.
use super::*;
use super::blob_stream::{PullInto, ReadAll, WholeRead};
use super::fetch_network::Download;
use super::fetch_body_stream::Owner;
use super::function_reachability::Edge;
use super::file_reader_interface::FileRead;
use std::borrow::Cow;
use std::collections::VecDeque;
use std::rc::Rc;

pub(super) type Backing = Rc<Vec<u8>>;
pub(super) type ContentType = Cow<'static, str>;
pub(super) const BODY_COPY_BATCH_BYTES: usize = 4096;

#[derive(Clone, Copy)]
pub(super) enum BodyValueKind {
    Blob,
    FormData,
}

impl BodyValueKind {
    pub(super) fn intrinsic(self) -> &'static str {
        match self {
            Self::Blob => "Blob",
            Self::FormData => "FormData",
        }
    }
}

enum BodyValueFormat {
    Blob(String),
    UrlEncoded,
    Multipart(String),
}

struct BodyReadTask {
    generation: u64,
    promise: usize,
    token: NativePromise,
    promise_realm: Option<usize>,
    destination: Option<u32>,
    source: ReadSource,
}

enum QueuedRead {
    Body(BodyReadTask),
    File(FileRead),
}

impl QueuedRead {
    fn generation(&self) -> u64 {
        match self {
            Self::Body(task) => task.generation,
            Self::File(task) => task.ticket,
        }
    }

    fn blob_task(&self, reader: usize) -> Option<&BodyReadTask> {
        match self {
            Self::Body(task) if task.belongs_to_blob_reader(reader) => Some(task),
            _ => None,
        }
    }
}

enum ReadSource {
    Fetch { owner: Owner, headers: usize, kind: BodyValueKind, read: BodyRead },
    Blob { stream: usize, reader: usize, into: Option<PullInto> },
    BlobValue(ReadAll),
}

enum BodyRead {
    Buffered(Backing),
    Terminal,
}

#[derive(Default)]
pub(super) struct BodyReadTasks {
    generation: u64,
    pending: VecDeque<QueuedRead>,
}

impl BodyReadTasks {
    pub(super) fn len(&self) -> usize {
        self.pending.len()
    }

    pub(super) fn reachability_edges(&self, add: &mut impl FnMut(Edge)) {
        for entry in &self.pending {
            let task = match entry {
                QueuedRead::Body(task) => task,
                QueuedRead::File(task) => {
                    add(Edge::Object(task.backing));
                    add(Edge::Object(task.read.blob));
                    continue;
                }
            };
            match &task.source {
                ReadSource::Fetch { owner, headers, .. } => {
                    add(Edge::Object(owner.id()));
                    add(Edge::Object(*headers));
                }
                ReadSource::Blob { stream, reader, .. } => {
                    add(Edge::Object(*stream));
                    add(Edge::Object(*reader));
                }
                ReadSource::BlobValue(read) => add(Edge::Object(read.blob)),
            }
            add(Edge::Object(task.promise));
        }
    }
}

pub(super) fn content_type_scratch(value: &Option<ContentType>) -> usize {
    match value {
        Some(Cow::Owned(text)) => text.capacity(),
        _ => 0,
    }
}

enum BufferedState {
    Null,
    Readable { backing: Backing, cursor: usize },
    Live(LiveBranch),
    Disturbed,
    Errored(usize),
}

pub(super) struct LiveBranch {
    pub(super) download: Download,
    pub(super) cursor: usize,
    pub(super) disturbed: bool,
    pub(super) ended: bool,
    pub(super) read_error: Option<usize>,
}

pub(super) struct BufferedBody {
    state: BufferedState,
    pub(super) stream: Option<usize>,
    pub(super) internally_locked: bool,
    pub(super) pipe_disturbed: bool,
    pub(super) request_source: Option<usize>,
}

impl BufferedBody {
    pub(super) fn from_backing(backing: Option<Backing>) -> Self {
        Self {
            state: backing.map_or(BufferedState::Null, |backing| BufferedState::Readable { backing, cursor: 0 }),
            stream: None,
            internally_locked: false,
            pipe_disturbed: false,
            request_source: None,
        }
    }

    pub(super) fn from_download(download: Download) -> Self {
        Self {
            state: BufferedState::Live(LiveBranch {
                download,
                cursor: 0,
                disturbed: false,
                ended: false,
                read_error: None,
            }),
            stream: None,
            internally_locked: false,
            pipe_disturbed: false,
            request_source: None,
        }
    }

    pub(super) fn live(&self) -> Option<&LiveBranch> {
        match &self.state {
            BufferedState::Live(branch) => Some(branch),
            _ => None,
        }
    }

    pub(super) fn live_mut(&mut self) -> Option<&mut LiveBranch> {
        match &mut self.state {
            BufferedState::Live(branch) => Some(branch),
            _ => None,
        }
    }

    pub(super) fn reachability_edges(&self, add: &mut impl FnMut(Edge)) {
        if let BufferedState::Errored(reason) = self.state {
            add(Edge::Object(reason));
        }
        if let Some(branch) = self.live() {
            branch.download.reachability_edges(add);
            if let Some(reason) = branch.read_error {
                add(Edge::Object(reason));
            }
        }
    }

    pub(super) fn is_null(&self) -> bool {
        matches!(self.state, BufferedState::Null)
    }

    pub(super) fn disturbed(&self) -> bool {
        self.pipe_disturbed || self.buffered_ended()
            || matches!(self.state, BufferedState::Readable { cursor: 1.., .. })
            || self.live().is_some_and(|branch| branch.disturbed)
    }

    pub(super) fn buffered_ended(&self) -> bool {
        matches!(self.state, BufferedState::Disturbed | BufferedState::Errored(_))
    }

    pub(super) fn buffered_error(&self) -> Option<usize> {
        match self.state {
            BufferedState::Errored(reason) => Some(reason),
            _ => None,
        }
    }

    pub(super) fn fail_buffered_read(&mut self, reason: usize) -> Option<Backing> {
        let backing = self.take();
        self.state = BufferedState::Errored(reason);
        backing
    }

    pub(super) fn backing(&self) -> Option<&Backing> {
        match &self.state {
            BufferedState::Readable { backing, .. } => Some(backing),
            _ => None,
        }
    }

    pub(super) fn buffered_read_data(&self) -> Option<(Backing, usize)> {
        match &self.state {
            BufferedState::Readable { backing, cursor } => Some((backing.clone(), *cursor)),
            _ => None,
        }
    }

    pub(super) fn advance_buffered_read(&mut self, length: usize) {
        let BufferedState::Readable { cursor, .. } = &mut self.state else {
            unreachable!("Only readable buffered bodies have a cursor");
        };
        *cursor += length;
    }

    pub(super) fn take(&mut self) -> Option<Backing> {
        if !matches!(self.state, BufferedState::Readable { .. }) {
            return None;
        }
        match std::mem::replace(&mut self.state, BufferedState::Disturbed) {
            BufferedState::Readable { backing, .. } => Some(backing),
            _ => unreachable!("a readable body has backing"),
        }
    }

    pub(super) fn fully_read(&mut self) -> Option<Backing> {
        let backing = self.take();
        // Fully reading a body acquires a default reader and leaves the
        // stream locked. The buffered path needs no exposed reader object.
        if backing.is_some() {
            self.internally_locked = true;
        }
        backing
    }
}

pub(super) enum Input {
    Null,
    Blob(usize),
    Text(String),
    Binary(Value),
    Params(usize),
    FormData(usize),
}

pub(super) fn body_storage(capacity: usize) -> Result<usize, Fault> {
    capacity
        .checked_add(std::mem::size_of::<Vec<u8>>() + 2 * std::mem::size_of::<usize>())
        .ok_or_else(|| Fault::new("Fetch body backing overflow."))
}

impl Runtime {
    pub(crate) fn next_fetch_body_read(&self) -> Option<u64> {
        self.body_read_tasks.pending.front().map(QueuedRead::generation)
    }

    pub(super) fn take_buffered_body_value(
        &mut self, owner: Owner, headers: usize, kind: BodyValueKind, host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let realm = self.objects[owner.id()].realm;
        self.with_intrinsic_realm(realm, |runtime| runtime.ensure_global_intrinsics(kind.intrinsic()))?;
        if self.buffered_body(owner).is_null() {
            return self.empty_body_value(realm, headers, kind, host);
        }

        self.prepare_buffered_proxy_finish(owner)?;
        let promise = self.queue_fetch_body_read(owner, headers, kind, false)?;
        self.finish_buffered_proxy(owner);
        Ok(promise)
    }

    pub(super) fn queue_fetch_body_read(
        &mut self, owner: Owner, headers: usize, kind: BodyValueKind, terminal: bool,
    ) -> Result<Value, Fault> {
        let realm = self.objects[owner.id()].realm;
        self.queue_body_read(realm, false, |runtime| {
            let body = runtime.buffered_body_mut(owner);
            let read = if terminal {
                body.live_mut().expect("terminal response has a stream").disturbed = true;
                body.internally_locked = true;
                BodyRead::Terminal
            } else {
                BodyRead::Buffered(body.fully_read().expect("readable buffered body"))
            };
            ReadSource::Fetch { owner, headers, kind, read }
        })
    }

    pub(super) fn queue_blob_stream_read(&mut self, stream: usize, reader: usize, internal: bool) -> Result<Value, Fault> {
        self.queue_body_read(self.objects[stream].realm, internal, |_| ReadSource::Blob { stream, reader, into: None })
    }

    pub(super) fn queue_blob_read_into(
        &mut self, stream: usize, reader: usize, view: binary_data::ReadIntoView, minimum: usize,
    ) -> Result<Value, Fault> {
        // The source is prepared only after reserving both the promise and the
        // task. A refusal before admission leaves the caller's buffer attached.
        self.queue_body_read(self.objects[stream].realm, false, |runtime| ReadSource::Blob {
            stream,
            reader,
            into: Some(PullInto::take(runtime, view, minimum)),
        })
    }

    pub(super) fn queue_whole_blob_read(&mut self, blob: usize, output: WholeRead) -> Result<Value, Fault> {
        let realm = self.objects[blob].realm;
        self.with_intrinsic_realm(realm, |runtime| {
            runtime.queue_body_read(realm, false, |_| ReadSource::BlobValue(ReadAll::new(blob, output)))
        })
    }

    fn next_body_read_generation(&self) -> Result<u64, Fault> {
        self.body_read_tasks.generation.checked_add(1)
            .ok_or_else(|| Fault::new("Body read task generation exhausted."))
    }

    fn queue_body_read(
        &mut self, realm: Option<usize>, internal: bool, prepare: impl FnOnce(&mut Self) -> ReadSource,
    ) -> Result<Value, Fault> {
        let generation = self.next_body_read_generation()?;
        let (token, promise) = self.new_unpublished_native_promise()?;
        let Value::Object(promise_id) = promise else { unreachable!() };
        if internal {
            self.mark_internal_stream_result(promise_id);
        }
        if let Err(error) = self.reserve_fetch_body_read() {
            self.discard_unpublished_native_promise(&token);
            return Err(error);
        }
        let destination = realm.and_then(|realm| self.window_realms.iter()
            .find_map(|(&window, &key)| (key == Some(realm)).then_some(window)));
        let source = prepare(self);
        self.body_read_tasks.generation = generation;
        self.body_read_tasks.pending.push_back(QueuedRead::Body(BodyReadTask {
            generation, promise: promise_id, token,
            promise_realm: self.active_realm, destination, source,
        }));
        self.pin_exported_value(&promise);
        Ok(promise)
    }

    fn reserve_fetch_body_read(&mut self) -> Result<(), Fault> {
        let old = self.body_read_tasks.pending.capacity();
        if self.body_read_tasks.pending.len() < old {
            return Ok(());
        }
        let capacity = old.checked_add(old.max(1))
            .ok_or_else(|| Fault::new("Fetch body task capacity overflow."))?;
        let slot = std::mem::size_of::<QueuedRead>();
        let bytes = capacity.checked_mul(slot)
            .ok_or_else(|| Fault::new("Fetch body task storage overflow."))?;
        self.fetch_body_room(bytes)?;
        self.work(bytes)?;
        let mut queue = VecDeque::new();
        queue.try_reserve_exact(capacity)
            .map_err(|_| Fault::new("Could not reserve a Fetch body task."))?;
        let actual = queue.capacity().checked_mul(slot)
            .ok_or_else(|| Fault::new("Fetch body task storage overflow."))?;
        self.fetch_body_room(actual)?;
        queue.append(&mut self.body_read_tasks.pending);
        self.body_read_tasks.pending = queue;
        self.value_bytes += actual - old * slot;
        Ok(())
    }

    fn pop_fetch_body_read(&mut self) -> Option<QueuedRead> {
        let task = self.body_read_tasks.pending.pop_front()?;
        self.release_empty_body_read_queue();
        Some(task)
    }

    fn release_empty_body_read_queue(&mut self) {
        if self.body_read_tasks.pending.is_empty() {
            self.value_bytes -= self.body_read_tasks.pending.capacity() * std::mem::size_of::<QueuedRead>();
            self.body_read_tasks.pending = VecDeque::new();
        }
    }

    pub(super) fn reserve_file_read(&mut self) -> Result<u64, Fault> {
        let ticket = self.next_body_read_generation()?;
        self.reserve_fetch_body_read()?;
        Ok(ticket)
    }

    pub(super) fn push_file_read(&mut self, task: FileRead) {
        self.body_read_tasks.generation = task.ticket;
        self.body_read_tasks.pending.push_back(QueuedRead::File(task));
    }

    pub(super) fn prepare_file_read_abort(&mut self) -> Result<(), Fault> {
        // The author-facing path pays for searching and moving queue entries
        // before exposing new state. Fatal dispatch cleanup still drains its
        // own record when the remaining job allowance cannot fund a scan.
        self.work(self.body_read_tasks.pending.len().saturating_mul(2))
    }

    pub(super) fn retire_file_read(&mut self, serial: u64) -> usize {
        let queue = &mut self.body_read_tasks.pending;
        let index = queue.iter().position(|entry| matches!(entry, QueuedRead::File(task) if task.serial == serial));
        let Some(QueuedRead::File(task)) = index.and_then(|index| queue.remove(index)) else {
            return 0;
        };
        let loaded = task.read.loaded();
        self.discard_whole_blob_read(task.read);
        self.release_empty_body_read_queue();
        loaded
    }

    pub(super) fn settle_pending_blob_reads(
        &mut self,
        reader: usize,
        host: &mut dyn Host,
        first: impl FnOnce(&mut Self, &mut dyn Host) -> Result<(), Fault>,
        mut settle: impl FnMut(&mut Self, usize, &mut Option<PullInto>, &mut dyn Host) -> Result<(), Fault>,
    ) -> Result<(), Fault> {
        let marker = self.transient_marker();
        let (tasks, bytes) = match self.claim_pending_blob_reads(reader) {
            Ok(claimed) => claimed,
            Err(error) => {
                self.restore_transient_marker(marker);
                self.retire_pending_blob_reads(reader);
                return Err(error);
            }
        };
        let mut result = first(self, host);
        for mut task in tasks {
            let ReadSource::Blob { into, .. } = &mut task.source else { unreachable!() };
            if result.is_ok() {
                result = settle(self, task.promise, into, host);
            }
            if let Some(into) = into.take() {
                into.discard(self);
            }
            if result.is_err() {
                self.retire_failed_fetch_promise(&task.token);
            }
        }
        self.value_bytes -= bytes;
        self.restore_transient_marker(marker);
        result
    }

    fn claim_pending_blob_reads(&mut self, reader: usize) -> Result<(Vec<BodyReadTask>, usize), Fault> {
        let len = self.body_read_tasks.pending.len();
        self.work(len)?;
        let count = self.body_read_tasks.pending.iter().filter(|entry| entry.blob_task(reader).is_some()).count();
        if count == 0 {
            return Ok((Vec::new(), 0));
        }
        let slot = std::mem::size_of::<BodyReadTask>();
        let size = |count: usize| count.checked_mul(slot)
            .ok_or_else(|| Fault::new("Blob read settlement storage overflow."));
        self.fetch_body_room(size(count)?)?;
        self.work(len.saturating_add(count))?;
        let mut tasks = Vec::new();
        tasks.try_reserve_exact(count).map_err(|_| Fault::new("Could not reserve Blob read settlement storage."))?;
        let bytes = size(tasks.capacity())?;
        self.fetch_body_room(bytes)?;
        self.value_bytes += bytes;
        for index in 0..len {
            if let Some(task) = self.body_read_tasks.pending[index].blob_task(reader) {
                let promise = task.promise;
                if let Err(error) = self.push_transient_root(Edge::Object(promise)) {
                    self.value_bytes -= bytes;
                    return Err(error);
                }
            }
        }
        // Detach every claimed request before resolution can run a then getter.
        // Synchronous reentry only sees the unrelated records in their original order.
        for _ in 0..len {
            let entry = self.body_read_tasks.pending.pop_front().unwrap();
            match entry {
                QueuedRead::Body(task) if task.belongs_to_blob_reader(reader) => tasks.push(task),
                _ => self.body_read_tasks.pending.push_back(entry),
            }
        }
        self.release_empty_body_read_queue();
        Ok((tasks, bytes))
    }

    pub(super) fn retire_pending_blob_reads(&mut self, reader: usize) {
        // The existing queue storage suffices for this terminal sweep, even
        // after a work, storage or transient-root refusal.
        for _ in 0..self.body_read_tasks.pending.len() {
            let entry = self.body_read_tasks.pending.pop_front().unwrap();
            match entry {
                QueuedRead::Body(task) if task.belongs_to_blob_reader(reader) => {
                    if let ReadSource::Blob { into: Some(into), .. } = task.source {
                        into.discard(self);
                    }
                    self.discard_internal_stream_result(task.promise);
                    self.retire_failed_fetch_promise(&task.token);
                }
                _ => self.body_read_tasks.pending.push_back(entry),
            }
        }
        self.release_empty_body_read_queue();
    }

    fn release_body_read(&mut self, owner: Owner, read: BodyRead) -> Result<(), Fault> {
        match read {
            BodyRead::Buffered(backing) => self.release_body_backing(Some(backing)),
            BodyRead::Terminal => {
                self.finish_terminal_body_read(owner.id());
                Ok(())
            }
        }
    }

    pub(crate) fn discard_fetch_body_reads(&mut self) {
        while let Some(entry) = self.pop_fetch_body_read() {
            let task = match entry {
                QueuedRead::Body(task) => task,
                QueuedRead::File(task) => {
                    self.discard_file_read(task);
                    continue;
                }
            };
            match task.source {
                ReadSource::Fetch { owner, read, .. } => {
                    let result = self.release_body_read(owner, read);
                    debug_assert!(result.is_ok());
                }
                ReadSource::BlobValue(read) => self.discard_whole_blob_read(read),
                ReadSource::Blob { reader, into, .. } => {
                    if let Some(into) = into { into.discard(self); }
                    self.discard_internal_stream_result(task.promise);
                    self.detach_retired_iteration_reader(reader);
                }
            }
        }
    }

    fn complete_blob_value_task(
        &mut self,
        mut task: BodyReadTask,
        inactive: bool,
        host: &mut dyn Host,
    ) -> Result<(), String> {
        if inactive {
            if let ReadSource::BlobValue(read) = task.source {
                self.discard_whole_blob_read(read);
            }
            return Ok(());
        }
        let ReadSource::BlobValue(read) = &mut task.source else { unreachable!() };
        let ready = match self.check_execution_time().and_then(|()| self.append_whole_blob_chunk(read)) {
            Ok(false) => match self.next_body_read_generation().and_then(|generation| {
                self.reserve_fetch_body_read()?;
                Ok(generation)
            }) {
                Ok(generation) => {
                    self.body_read_tasks.generation = generation;
                    task.generation = generation;
                    self.body_read_tasks.pending.push_back(QueuedRead::Body(task));
                    return Ok(());
                }
                Err(error) => Err(error),
            },
            Ok(true) => Ok(()),
            Err(error) => Err(error),
        };
        let ReadSource::BlobValue(read) = task.source else { unreachable!() };
        let mut unread = Some(read);
        let marker = self.transient_marker();
        let result = self.with_intrinsic_realm(task.promise_realm, |runtime| {
            let read = unread.take().unwrap();
            let prepared = match ready.and_then(|()| {
                runtime.check_execution_time()?;
                runtime.push_transient_root(Edge::Object(task.promise))
            }) {
                Ok(()) => runtime.finish_whole_blob_read(read),
                Err(error) => {
                    runtime.discard_whole_blob_read(read);
                    Err(error)
                }
            };
            match prepared {
                Ok(value) => runtime.resolve_promise(task.promise, value, host),
                Err(error) => runtime.finish_async_result(task.promise, Err(error), host),
            }
        });
        // Realm activation can refuse before it calls the settlement closure.
        if let Some(read) = unread {
            self.discard_whole_blob_read(read);
        }
        self.restore_transient_marker(marker);
        self.finish_fetch_terminal_settlement(&task.token, result)
    }

    pub(crate) fn complete_fetch_body_read(&mut self, generation: u64, host: &mut dyn Host) -> Result<(), String> {
        if self.next_fetch_body_read() != Some(generation) {
            return Ok(());
        }
        let task = match self.pop_fetch_body_read().unwrap() {
            QueuedRead::Body(task) => task,
            QueuedRead::File(task) => {
                let result = self.complete_file_read(task, host).map(|()| Value::Undefined);
                return self.finish_invocation(result, host).map(|_| ());
            }
        };
        let inactive = task.destination.is_some_and(|window| !host.child_window_document_active(window));
        if matches!(task.source, ReadSource::BlobValue(_)) {
            return self.complete_blob_value_task(task, inactive, host);
        }
        let marker = self.transient_marker();
        let result = (|| {
            let (owner, headers, kind, read) = match task.source {
                ReadSource::Fetch { owner, headers, kind, read } => (owner, headers, kind, read),
                ReadSource::Blob { stream, reader, mut into } => {
                    return if inactive {
                        if let Some(into) = into { into.discard(self); }
                        self.discard_internal_stream_result(task.promise);
                        self.detach_retired_iteration_reader(reader);
                        Ok(())
                    } else {
                        let result = self.complete_blob_stream_read(stream, reader, task.promise, &mut into, host);
                        if let Some(into) = into { into.discard(self); }
                        if result.is_err() {
                            self.discard_internal_stream_result(task.promise);
                            self.retire_blob_stream_after_refusal(stream, reader);
                            self.detach_retired_iteration_reader(reader);
                        }
                        result
                    };
                }
                ReadSource::BlobValue(_) => unreachable!(),
            };
            if inactive {
                return self.release_body_read(owner, read);
            }
            let prepare = self.push_transient_root(Edge::Object(task.promise)).and_then(|()| {
                let realm = self.objects[owner.id()].realm;
                match &read {
                    BodyRead::Buffered(bytes) => self.create_rooted_body_value(realm, bytes, headers, kind, host),
                    BodyRead::Terminal => self.prepare_terminal_body_value(owner.id(), realm, headers, kind, host),
                }
            });
            self.release_body_read(owner, read)?;
            self.with_intrinsic_realm(task.promise_realm, |runtime| match prepare {
                Ok(value) => runtime.resolve_promise(task.promise, value, host),
                Err(error) => runtime.finish_async_result(task.promise, Err(error), host),
            })
        })();
        self.restore_transient_marker(marker);
        self.finish_fetch_terminal_settlement(&task.token, result)
    }

    pub(super) fn create_rooted_body_value(
        &mut self, realm: Option<usize>, bytes: &[u8], headers: usize, kind: BodyValueKind, host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        self.with_intrinsic_realm(realm, |runtime| {
            let format = runtime.fetch_body_format(headers, kind)?;
            match &format {
                BodyValueFormat::Multipart(boundary) if !bytes.is_empty() => {
                    // Realm roots must never be created inside the rollback scope.
                    runtime.headers_hold(boundary.capacity(), |runtime| runtime.ensure_global_intrinsics("File"))?;
                }
                _ => {}
            }
            runtime.prepare_fetch_values(|runtime| {
                let value = match format {
                    BodyValueFormat::Blob(media_type) => runtime.blob_from_native_bytes(bytes, media_type)?,
                    BodyValueFormat::UrlEncoded => runtime.form_data_from_urlencoded(bytes)?,
                    BodyValueFormat::Multipart(boundary) => runtime.headers_hold(boundary.capacity(), |runtime| {
                        runtime.form_data_from_multipart(bytes, boundary.as_bytes(), host)
                    })?,
                };
                runtime.push_transient_value(&value)?;
                Ok(value)
            })
        })
    }

    fn empty_body_value(
        &mut self, realm: Option<usize>, headers: usize, kind: BodyValueKind, host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let (token, promise) = self.new_unpublished_native_promise()?;
        let Value::Object(promise_id) = promise else { unreachable!() };
        let marker = self.transient_marker();
        let result = self.push_transient_value(&promise)
            .and_then(|()| self.create_rooted_body_value(realm, &[], headers, kind, host));
        let settled = match result {
            Ok(value) => self.resolve_promise(promise_id, value, host),
            Err(error) => {
                self.restore_transient_marker(marker);
                self.discard_unpublished_native_promise(&token);
                return match kind {
                    BodyValueKind::Blob => Err(error),
                    BodyValueKind::FormData => self.rejected_native_operation(error),
                };
            }
        };
        self.restore_transient_marker(marker);
        if settled.is_err() && matches!(kind, BodyValueKind::FormData) {
            self.retire_failed_fetch_promise(&token);
        }
        settled.map(|()| {
            self.pin_exported_value(&promise);
            promise
        })
    }

    // The selected guard-filtered header list is the only metadata source.
    fn fetch_body_format(&mut self, headers: usize, kind: BodyValueKind) -> Result<BodyValueFormat, Fault> {
        let media_type = self.fetch_body_mime(headers)?;
        match kind {
            BodyValueKind::Blob => {
                let text = media_type.map(|mime| mime.serialize()).transpose().map_err(Fault::new)?
                    .unwrap_or_default();
                Ok(BodyValueFormat::Blob(text))
            }
            BodyValueKind::FormData => match media_type {
                Some(mime) if mime.essence == "application/x-www-form-urlencoded" => Ok(BodyValueFormat::UrlEncoded),
                Some(mime) if mime.essence == "multipart/form-data" => {
                    let boundary = mime.parameters.into_iter().find_map(|(name, value)| (name == "boundary").then_some(value))
                        .ok_or_else(|| Fault::exception("TypeError", "Missing multipart form data boundary."))?;
                    Ok(BodyValueFormat::Multipart(boundary))
                }
                _ => Err(Fault::exception("TypeError", "Unsupported FormData body media type.")),
            },
        }
    }

    pub(super) fn multipart_file_type(&mut self, input: &[u8]) -> Result<String, Fault> {
        self.work(input.len())?;
        self.fetch_body_room(input.len())?;
        let mut normalized = String::new();
        normalized.try_reserve_exact(input.len())
            .map_err(|_| Fault::new("Could not reserve multipart File type."))?;
        self.fetch_body_room(normalized.capacity())?;
        for chunk in input.chunks(super::form_data_api::FORM_PARSE_BATCH) {
            self.check_execution_time()?;
            for &byte in chunk {
                if !(b' '..=b'~').contains(&byte) {
                    return Ok(String::new());
                }
                normalized.push(char::from(byte.to_ascii_lowercase()));
            }
        }
        // The part header lane already trims edge whitespace. Printable
        // ASCII excludes other whitespace that native MIME parsing trims.
        if !normalized.is_empty()
            && mime::inspect_trimmed_essence(&normalized, || self.check_execution_time())?.is_none()
        {
            return Ok(String::new());
        }
        Ok(normalized)
    }

    fn fetch_body_mime(&mut self, headers: usize) -> Result<Option<mime::Mime>, Fault> {
        let length = self.native_content_type(headers).map_or(0, str::len);
        self.work(length)?;
        if let Some(value) = self.native_content_type(headers) {
            // Charge the parser's temporary strings and parameter tables
            // before allocation. The output's actual capacity is checked
            // together with the immutable Blob bytes before publication.
            let parameter_slots = value.bytes().filter(|byte| *byte == b';').count();
            let scratch = length.saturating_mul(8).saturating_add(parameter_slots.saturating_mul(256));
            self.fetch_body_room(scratch)?;
            mime::extract_content_type(value).map_err(Fault::new)
        } else {
            Ok(None)
        }
    }

    // This scope stages unpublished identities without invoking author code.
    // Callers initialize needed realm intrinsics before entering it.
    pub(super) fn prepare_fetch_values<T>(
        &mut self,
        prepare: impl FnOnce(&mut Self) -> Result<T, Fault>,
    ) -> Result<T, Fault> {
        self.stage_native_values(|runtime, retain| {
            let result = prepare(runtime);
            *retain = result.is_ok();
            result
        })
    }

    // Mark retention before exposing staged values to author code. An
    // unobserved result may also be consumed natively and then discarded.
    pub(super) fn stage_native_values<T>(
        &mut self,
        prepare: impl FnOnce(&mut Self, &mut bool) -> Result<T, Fault>,
    ) -> Result<T, Fault> {
        let (objects, properties, values, binary) = (
            self.objects.checkpoint(),
            self.properties,
            self.value_bytes,
            self.retained_binary,
        );
        let mut retain = false;
        let result = prepare(self, &mut retain);
        if !retain {
            self.objects.roll_back(&objects, &mut self.free_objects);
            self.properties = properties;
            self.value_bytes = values;
            self.retained_binary = binary;
        }
        result
    }

    pub(super) fn fetch_body_room(&self, bytes: usize) -> Result<(), Fault> {
        self.value_bytes
            .checked_add(bytes)
            .filter(|n| *n <= self.limits.heap.retained_values)
            .map(|_| ())
            .ok_or_else(|| Fault::new("Fetch body retained storage allowance exhausted."))
    }

    pub(super) fn release_body_backing(&mut self, body: Option<Backing>) -> Result<(), Fault> {
        if let Some(bytes) = body.filter(|bytes| Rc::strong_count(bytes) == 1) {
            self.value_bytes = self
                .value_bytes
                .checked_sub(body_storage(bytes.capacity())?)
                .ok_or_else(|| Fault::new("Fetch body storage ownership mismatch."))?;
        }
        Ok(())
    }
    pub(super) fn fetch_usv(&mut self, value: Value, host: &mut dyn Host) -> Result<String, Fault> {
        let primitive = self.primitive_with_hint(value, true, host)?;
        self.work(primitive.bytes())?;
        if let Value::StringUnits(units) = primitive {
            let mut text = String::new();
            for c in std::char::decode_utf16(units.iter().copied()) {
                let mut bytes = [0; 4];
                self.append_string(&mut text, c.unwrap_or('\u{fffd}').encode_utf8(&mut bytes))?;
            }
            return Ok(text);
        }
        primitive.script_text()
    }
    pub(super) fn fetch_body_input(
        &mut self,
        value: Value,
        host: &mut dyn Host,
    ) -> Result<Input, Fault> {
        if matches!(value, Value::Null | Value::Undefined) {
            return Ok(Input::Null);
        }
        if let Value::Object(id) = value {
            if let Some(input) = self.native_body_input(id)? {
                return Ok(input);
            }
            if self.is_fetch_body_stream(id) {
                return Err(Fault::new("Streaming Fetch BodyInit is not implemented."));
            }
        }
        Ok(Input::Text(self.fetch_usv(value, host)?))
    }
    pub(super) fn native_body_input(&self, id: usize) -> Result<Option<Input>, Fault> {
        let object = self.object(id)?;
        Ok(if object.blob.is_some() {
            Some(Input::Blob(id))
        } else if object.form_data.as_deref().is_some_and(form_data_api::Data::is_entry_list) {
            Some(Input::FormData(id))
        } else if matches!(
            object.binary,
            Some(binary_data::Data::Buffer(_) | binary_data::Data::Typed(_) | binary_data::Data::View(_))
        ) {
            Some(Input::Binary(Value::Object(id)))
        } else if matches!(object.url, Some(url_api::Data::Params { .. })) {
            Some(Input::Params(id))
        } else {
            None
        })
    }

    pub(super) fn fetch_body_extract(
        &mut self,
        input: Input,
        host: &mut dyn Host,
    ) -> Result<(Option<Backing>, Option<ContentType>, usize), Fault> {
        if matches!(input, Input::Null) {
            return Ok((None, None, 0));
        }
        let (bytes, content_type) = self.snapshot_body_input(input, host)?;
        let storage = body_storage(bytes.capacity())?;
        Ok((Some(Rc::new(bytes)), content_type, storage))
    }

    pub(super) fn snapshot_body_input(
        &mut self,
        input: Input,
        host: &mut dyn Host,
    ) -> Result<(Vec<u8>, Option<ContentType>), Fault> {
        let (bytes, content_type) = match input {
            Input::Null => return Err(Fault::new("Cannot snapshot an absent request body.")),
            Input::Blob(id) => {
                let blob = self.objects[id].blob.as_ref().unwrap();
                let length = blob.bytes().len();
                let type_length = blob.media_type().len();
                let combined = |capacity, metadata| {
                    body_storage(capacity)?.checked_add(metadata)
                        .ok_or_else(|| Fault::new("Fetch Blob BodyInit storage overflow."))
                };
                self.work(length.saturating_add(type_length))?;
                self.fetch_body_room(combined(length, type_length)?)?;
                self.check_execution_time()?;
                let mut bytes = Vec::new();
                bytes.try_reserve_exact(length)
                    .map_err(|_| Fault::new("Could not reserve Fetch Blob body bytes."))?;
                self.fetch_body_room(combined(bytes.capacity(), type_length)?)?;
                let mut media_type = String::new();
                media_type.try_reserve_exact(type_length)
                    .map_err(|_| Fault::new("Could not reserve Fetch Blob media type."))?;
                self.fetch_body_room(combined(bytes.capacity(), media_type.capacity())?)?;
                for start in (0..length).step_by(BODY_COPY_BATCH_BYTES) {
                    self.check_execution_time()?;
                    let end = (start + BODY_COPY_BATCH_BYTES).min(length);
                    let blob = self.objects[id].blob.as_ref().unwrap();
                    bytes.extend_from_slice(&blob.bytes()[start..end]);
                }
                let mut start = 0;
                while start < type_length {
                    self.check_execution_time()?;
                    let source = self.objects[id].blob.as_ref().unwrap().media_type();
                    let end = source.floor_char_boundary((start + BODY_COPY_BATCH_BYTES).min(type_length));
                    media_type.push_str(&source[start..end]);
                    start = end;
                }
                (bytes, (!media_type.is_empty()).then_some(Cow::Owned(media_type)))
            }
            Input::Text(text) => (text.into_bytes(), Some(Cow::Borrowed("text/plain;charset=UTF-8"))),
            Input::Params(id) => {
                let text = self.serialize_params_body(id)?;
                (
                    text.into_bytes(),
                    Some(Cow::Borrowed("application/x-www-form-urlencoded;charset=UTF-8")),
                )
            }
            Input::FormData(id) => {
                let (bytes, media_type) = self.snapshot_multipart_form_data(id, host)?;
                (bytes, Some(Cow::Owned(media_type)))
            }
            Input::Binary(value) => {
                let range = self.binary_source_range(&value)?;
                let (_, _, length) = range;
                self.work(length)?;
                self.fetch_body_room(body_storage(length)?)?;
                self.check_execution_time()?;
                let mut bytes = Vec::new();
                bytes
                    .try_reserve_exact(length)
                    .map_err(|_| Fault::new("Could not reserve Fetch body bytes."))?;
                self.fetch_body_room(body_storage(bytes.capacity())?)?;
                for start in (0..length).step_by(BODY_COPY_BATCH_BYTES) {
                    self.check_execution_time()?;
                    let end = (start + BODY_COPY_BATCH_BYTES).min(length);
                    bytes.extend_from_slice(&self.binary_source_bytes(range)?[start..end]);
                }
                (bytes, None)
            }
        };
        self.fetch_body_room(body_storage(bytes.capacity())?)?;
        Ok((bytes, content_type))
    }
    pub(super) fn fetch_body_consume(
        &mut self,
        body: Option<Backing>,
        realm: Option<usize>,
        kind: &str,
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        // A consumed branch releases its source. The last branch refunds the
        // shared immutable byte backing after processing, including failures.
        let bytes = body.as_deref().map_or(&[][..], |bytes| bytes.as_slice());
        let result = self.fetch_body_consume_bytes(bytes, realm, kind, host);
        self.release_body_backing(body)?;
        result
    }

    pub(super) fn fetch_body_consume_bytes(
        &mut self,
        bytes: &[u8],
        realm: Option<usize>,
        kind: &str,
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        self.work(bytes.len())?;
        if matches!(kind, "arrayBuffer" | "bytes") {
            return self.with_intrinsic_realm(realm, |runtime| {
                let id = if kind == "arrayBuffer" {
                    runtime.new_buffer(bytes.len())?
                } else {
                    runtime.new_typed(binary_data::Kind::U8, bytes.len())?
                };
                let buffer = if kind == "arrayBuffer" {
                    id
                } else {
                    runtime.typed_view(id).unwrap().buffer
                };
                runtime.buffer_bytes_mut(buffer)?.copy_from_slice(bytes);
                Ok(Value::Object(id))
            });
        }
        let text = self.decode_body_utf8(bytes)?;
        if kind == "json" {
            self.json_parse_builtin(&[Value::String(text)], host)
        } else {
            self.checked_value(Value::String(text))
        }
    }
}

impl BodyReadTask {
    fn belongs_to_blob_reader(&self, reader: usize) -> bool {
        matches!(self.source, ReadSource::Blob { reader: owner, .. } if owner == reader)
    }
}
