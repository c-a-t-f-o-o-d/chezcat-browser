//! Original Fetch and Blob byte stream readers.
//! https://streams.spec.whatwg.org/#rs-default-reader-class
use super::blob_stream;
use super::fetch_body::BufferedBody;
use super::fetch_network::{DownloadState, WaitKind, Waiter};
use super::function_reachability::Edge;
use super::*;

#[path = "fetch_stream_iteration.rs"]
mod stream_iteration;
pub(super) use stream_iteration::IterationReaction;
#[path = "readable_stream_controller.rs"]
mod readable_controller;
pub(super) use readable_controller::ControllerStep;
#[path = "readable_stream_tee.rs"]
mod readable_tee;
pub(super) use readable_tee::TeeStep;
#[path = "stream_piping.rs"]
mod stream_piping;
pub(super) use stream_piping::{Pipe, PipeStep};

#[derive(Clone, Copy)]
pub(super) enum Owner {
    Request(usize),
    Response(usize),
}

impl Owner {
    pub(super) fn id(self) -> usize {
        match self {
            Self::Request(id) | Self::Response(id) => id,
        }
    }
}

#[derive(Clone, Copy)]
enum Handle {
    Stream {
        owner: Option<Owner>,
        reader: Option<usize>,
    },
    BlobStream {
        source: blob_stream::Source,
        reader: Option<usize>,
    },
    ScriptStream {
        controller: usize,
        reader: Option<usize>,
    },
    DefaultController {
        stream: usize,
    },
    Iterator {
        reader: Option<usize>,
        active: Option<usize>,
        ongoing: Option<usize>,
        prevent_cancel: bool,
        retired: bool,
    },
    Reader {
        stream: Option<usize>,
        closed: usize,
        byob: bool,
        iteration: Option<usize>,
    },
}

pub(super) struct Data(
    Handle,
    Option<Box<readable_controller::Source>>,
    Option<Box<readable_tee::Tee>>,
);

impl Data {
    pub(super) fn reachability_edges(&self, add: &mut impl FnMut(Edge)) {
        match self.0 {
            Handle::Stream { owner, reader } => {
                if let Some(owner) = owner {
                    add(Edge::Object(owner.id()));
                }
                if let Some(reader) = reader {
                    add(Edge::Object(reader));
                }
            }
            Handle::BlobStream { source, reader } => {
                source.reachability_edges(add);
                if let Some(reader) = reader {
                    add(Edge::Object(reader));
                }
            }
            Handle::ScriptStream { controller, reader } => {
                add(Edge::Object(controller));
                if let Some(reader) = reader {
                    add(Edge::Object(reader));
                }
            }
            Handle::DefaultController { stream } => add(Edge::Object(stream)),
            Handle::Iterator { reader, active, ongoing, .. } => {
                for object in [reader, active, ongoing].into_iter().flatten() {
                    add(Edge::Object(object));
                }
            }
            Handle::Reader { stream, closed, iteration, .. } => {
                if let Some(stream) = stream {
                    add(Edge::Object(stream));
                }
                add(Edge::Object(closed));
                if let Some(iterator) = iteration {
                    add(Edge::Object(iterator));
                }
            }
        }
        if let Some(source) = &self.1 {
            source.reachability_edges(add);
        }
        if let Some(tee) = &self.2 {
            tee.reachability_edges(add);
        }
    }
}

#[derive(Default)]
pub(super) struct Roots {
    stream: Option<usize>,
    reader: Option<usize>,
    byob_reader: Option<usize>,
    async_iterator: Option<usize>,
    default_controller: Option<usize>,
}

impl Roots {
    pub(super) fn reachability_edges(&self, add: &mut impl FnMut(Edge)) {
        for id in [self.stream, self.reader, self.byob_reader, self.async_iterator, self.default_controller].into_iter().flatten() {
            add(Edge::Object(id));
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Op {
    ReaderConstructor(bool),
    StreamConstructor,
    ControllerConstructor,
    ControllerDesiredSize,
    ControllerEnqueue,
    ControllerClose,
    ControllerError,
    Locked,
    GetReader,
    CancelStream,
    Values,
    PipeTo,
    PipeThrough,
    Tee,
    IteratorIdentity,
    IteratorNext,
    IteratorReturn,
    Closed,
    Read,
    ReadInternal,
    ReadInto,
    CancelReader,
    Release,
}

fn type_error(message: &str) -> Fault {
    Fault::exception("TypeError", message)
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

    #[test]
    fn fetch_buffered_byob_error_commit_follows_closed_promise_commit() {
        let mut runtime = Runtime::for_capacity_test();
        runtime.execute(r#"
            var response = new Response('x'), reader = response.body.getReader({mode:'byob'});
            reader.closed.catch(function() {});
        "#, &mut NoHost).unwrap();
        let Value::Object(response) = runtime.binding_value(runtime.global_environment, "response").unwrap() else { unreachable!() };
        let reader = runtime.binding_value(runtime.global_environment, "reader").unwrap();
        let (_, _, closed) = runtime.checked_body_reader(&reader).unwrap();
        let Value::Object(reason) = runtime.error_object("TypeError", Some("Incomplete element.".into())).unwrap() else { unreachable!() };
        let owner = Owner::Response(response);

        runtime.steps = 0;
        assert!(runtime.fail_buffered_pull_into(owner, closed, reason).is_err());
        assert!(runtime.stream_promise_pending(closed));
        assert!(!runtime.buffered_body(owner).disturbed());
        assert_eq!(runtime.buffered_body(owner).backing().unwrap().as_slice(), b"x");

        runtime.begin_job();
        runtime.limits.capacity.promises = 0;
        let refusal = runtime.fail_buffered_pull_into(owner, closed, reason).unwrap_err();
        assert!(refusal.message.contains("Microtask queue limit"));
        assert!(!runtime.stream_promise_pending(closed));
        assert!(runtime.buffered_body(owner).disturbed());
        assert_eq!(runtime.buffered_body(owner).buffered_error(), Some(reason));
        assert!(runtime.buffered_body(owner).backing().is_none());
    }
}

impl Runtime {
    fn ensure_fetch_body_streams(&mut self) -> Result<(), Fault> {
        self.ensure_global_intrinsics("ReadableStreamDefaultReader")
    }

    pub(super) fn initialize_fetch_body_streams(&mut self) -> Result<(), Fault> {
        let stream = self.new_object(None)?;
        let reader = self.new_object(None)?;
        let byob_reader = self.new_object(None)?;
        for (prototype, tag) in [
            (stream, "ReadableStream"),
            (reader, "ReadableStreamDefaultReader"),
            (byob_reader, "ReadableStreamBYOBReader"),
        ] {
            self.store_symbol_property(
                prototype,
                self.symbol_to_string_tag.unwrap(),
                Value::String(tag.into()),
                Some((false, false, true)),
            )?;
        }
        for (prototype, name, operation) in [
            (stream, "locked", Op::Locked),
            (reader, "closed", Op::Closed),
            (byob_reader, "closed", Op::Closed),
        ] {
            let Value::Function(get) =
                self.native_function(Builtin::FetchBodyStream(operation), &format!("get {name}"))?
            else {
                unreachable!()
            };
            self.store_accessor_property(
                prototype,
                name.into(),
                Accessors {
                    get: Some(get),
                    set: None,
                },
                (true, true),
            )?;
        }
        for (prototype, name, operation) in [
            (stream, "getReader", Op::GetReader),
            (stream, "cancel", Op::CancelStream),
            (stream, "pipeTo", Op::PipeTo),
            (stream, "pipeThrough", Op::PipeThrough),
            (stream, "tee", Op::Tee),
            (reader, "read", Op::Read),
            (reader, "cancel", Op::CancelReader),
            (reader, "releaseLock", Op::Release),
            (byob_reader, "read", Op::ReadInto),
            (byob_reader, "cancel", Op::CancelReader),
            (byob_reader, "releaseLock", Op::Release),
        ] {
            let function = self.native_function(Builtin::FetchBodyStream(operation), name)?;
            self.store_property(prototype, name.into(), function, Some((true, true, true)))?;
        }
        for (prototype, name, byob) in [
            (reader, "ReadableStreamDefaultReader", false),
            (byob_reader, "ReadableStreamBYOBReader", true),
        ] {
            let constructor = self.native_function(Builtin::FetchBodyStream(Op::ReaderConstructor(byob)), name)?;
            self.put_binding(self.global_environment, name.into(), Some(constructor), Declaration::Var, false)?;
            self.constructor_prototype(name, Value::Object(prototype))?;
        }
        let default_controller = self.initialize_readable_default_controller(stream)?;
        self.fetch_body_stream_roots = Roots {
            stream: Some(stream),
            reader: Some(reader),
            byob_reader: Some(byob_reader),
            async_iterator: Some(self.initialize_stream_iteration(stream)?),
            default_controller: Some(default_controller),
        };
        Ok(())
    }

    pub(super) fn buffered_body(&self, owner: Owner) -> &BufferedBody {
        match owner {
            Owner::Request(id) => &self.objects[id].request.as_ref().unwrap().body,
            Owner::Response(id) => &self.objects[id].response.as_ref().unwrap().body,
        }
    }

    pub(super) fn buffered_body_mut(&mut self, owner: Owner) -> &mut BufferedBody {
        match owner {
            Owner::Request(id) => &mut self.objects[id].request.as_mut().unwrap().body,
            Owner::Response(id) => &mut self.objects[id].response.as_mut().unwrap().body,
        }
    }

    fn body_handle(&self, id: usize) -> Option<Handle> {
        self.objects
            .get(id)?
            .fetch_body_stream
            .as_ref()
            .map(|data| data.0)
    }

    pub(super) fn is_fetch_body_stream(&self, id: usize) -> bool {
        matches!(self.body_handle(id), Some(Handle::Stream { .. } | Handle::BlobStream { .. } | Handle::ScriptStream { .. }))
    }

    fn new_body_handle(
        &mut self,
        handle: Handle,
        prototype: Option<usize>,
    ) -> Result<usize, Fault> {
        let bytes = std::mem::size_of::<Data>();
        self.fetch_body_room(bytes)?;
        self.value_bytes += bytes;
        let id = match self.new_object(None) {
            Ok(id) => id,
            Err(error) => {
                self.value_bytes -= bytes;
                return Err(error);
            }
        };
        self.objects[id].fetch_body_stream = Some(Box::new(Data(handle, None, None)));
        self.objects[id].prototype = prototype.map(Ordinary::Object);
        Ok(id)
    }

    pub(super) fn new_blob_stream(&mut self, blob: usize) -> Result<Value, Fault> {
        let realm = self.objects[blob].realm;
        self.with_intrinsic_realm(realm, |runtime| {
            runtime.ensure_fetch_body_streams()?;
            let stream = runtime.new_body_handle(
                Handle::BlobStream {
                    source: blob_stream::Source::Open { blob, offset: 0 },
                    reader: None,
                },
                runtime.fetch_body_stream_roots.stream,
            )?;
            Ok(Value::Object(stream))
        })
    }

    pub(super) fn get_fetch_body_stream(&mut self, owner: Owner) -> Result<Value, Fault> {
        let body = self.buffered_body(owner);
        if body.is_null() {
            return Ok(Value::Null);
        }
        if let Some(stream) = body.stream {
            return Ok(Value::Object(stream));
        }
        let realm = self.objects[owner.id()].realm;
        self.with_intrinsic_realm(realm, |runtime| {
            runtime.ensure_fetch_body_streams()?;
            let stream = runtime.new_body_handle(
                Handle::Stream {
                    owner: Some(owner),
                    reader: None,
                },
                runtime.fetch_body_stream_roots.stream,
            )?;
            runtime.buffered_body_mut(owner).stream = Some(stream);
            Ok(Value::Object(stream))
        })
    }

    pub(super) fn fetch_body_unusable(&self, owner: Owner) -> bool {
        let body = self.buffered_body(owner);
        body.disturbed()
            || body.stream.is_some_and(|id| {
                matches!(
                    self.body_handle(id),
                    Some(Handle::Stream {
                        reader: Some(_),
                        ..
                    })
                )
            })
    }

    fn body_stream_locked(&self, owner: Option<Owner>, reader: Option<usize>) -> bool {
        reader.is_some() || owner.is_none_or(|owner| self.buffered_body(owner).internally_locked)
    }

    pub(super) fn prepare_buffered_proxy_finish(&mut self, mut owner: Owner) -> Result<(), Fault> {
        while let Some(source) = self.buffered_body(owner).request_source {
            self.step()?;
            owner = Owner::Request(source);
        }
        Ok(())
    }

    pub(super) fn finish_buffered_proxy(&mut self, mut owner: Owner) {
        while let Some(source) = self.buffered_body_mut(owner).request_source.take() {
            owner = Owner::Request(source);
            self.buffered_body_mut(owner).internally_locked = false;
        }
    }

    pub(super) fn tee_buffered_body(&mut self, owner: Owner) {
        if let Some(stream) = self.buffered_body_mut(owner).stream.take() {
            // Each replacement branch can read the same immutable backing.
            // The original exposed stream remains locked by the tee.
            self.objects[stream].fetch_body_stream.as_mut().unwrap().0 = Handle::Stream {
                owner: None,
                reader: None,
            };
        }
    }

    fn checked_body_stream(
        &self,
        value: &Value,
        host: &mut dyn Host,
    ) -> Result<(usize, Option<Owner>, Option<usize>), Fault> {
        if let Value::Object(id) = value {
            if let Some(Handle::Stream { owner, reader }) = self.body_handle(*id) {
                if let Some(Owner::Request(owner)) = owner {
                    self.request_id(&Value::Object(owner), host)?;
                }
                return Ok((*id, owner, reader));
            }
        }
        Err(type_error(
            "ReadableStream operation has an incompatible receiver.",
        ))
    }

    fn checked_body_reader(&self, value: &Value) -> Result<(usize, Option<usize>, usize), Fault> {
        if let Value::Object(id) = value {
            if let Some(Handle::Reader { stream, closed, .. }) = self.body_handle(*id) {
                return Ok((*id, stream, closed));
            }
        }
        Err(type_error(
            "ReadableStreamDefaultReader operation has an incompatible receiver.",
        ))
    }

    fn reader_options_byob(
        &mut self,
        options: &Value,
        host: &mut dyn Host,
    ) -> Result<bool, Fault> {
        if !matches!(options, Value::Undefined | Value::Null) {
            if Ordinary::from_value(options).is_none() && !matches!(options, Value::Host(_)) {
                return Err(type_error(
                    "ReadableStream reader options must be a dictionary.",
                ));
            }
            let mode = self.read_property(options, "mode", host)?;
            if !matches!(mode, Value::Undefined) {
                let mode = self.fetch_usv(mode, host)?;
                return if mode == "byob" { Ok(true) }
                    else { Err(type_error("Invalid ReadableStream reader mode.")) };
            }
        }
        Ok(false)
    }

    fn stream_reader_prototype(&self, byob: bool) -> Option<Ordinary> {
        if byob {
            self.fetch_body_stream_roots.byob_reader
        } else {
            self.fetch_body_stream_roots.reader
        }
        .map(Ordinary::Object)
    }

    fn checked_reader_stream(&self, value: &Value, host: &mut dyn Host) -> Result<usize, Fault> {
        if let Value::Object(id) = value {
            if matches!(self.body_handle(*id), Some(Handle::BlobStream { .. } | Handle::ScriptStream { .. })) {
                return Ok(*id);
            }
        }
        self.checked_body_stream(value, host).map(|(stream, _, _)| stream)
    }

    pub(super) fn construct_stream_reader(
        &mut self,
        byob: bool,
        args: &[Value],
        new_target: Option<usize>,
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        self.check_native_call_stack("ReadableStream reader constructor")?;
        self.call_depth += 1;
        let result = (|| {
            let stream = self.checked_reader_stream(args.first().unwrap_or(&Value::Undefined), host)?;
            let prototype = self.deferred_instance_prototype(
                new_target,
                "ReadableStreamDefaultReader",
                |runtime| runtime.stream_reader_prototype(byob),
                host,
            )?;
            self.acquire_stream_reader(stream, byob, prototype, host)
        })();
        self.call_depth -= 1;
        result
    }

    fn get_stream_reader(
        &mut self,
        this: &Value,
        options: &Value,
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let stream = self.checked_reader_stream(this, host)?;
        let byob = self.reader_options_byob(options, host)?;
        let realm = self.objects[stream].realm;
        self.with_intrinsic_realm(realm, |runtime| {
            let prototype = runtime.stream_reader_prototype(byob);
            runtime.acquire_stream_reader(stream, byob, prototype, host)
        })
    }

    fn acquire_stream_reader(
        &mut self,
        stream: usize,
        byob: bool,
        prototype: Option<Ordinary>,
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        if let Some((source, reader)) = self.blob_stream_source(stream) {
            return self.acquire_blob_reader(stream, source, reader, byob, prototype);
        }
        if matches!(self.body_handle(stream), Some(Handle::ScriptStream { .. })) {
            return self.acquire_programmable_reader(stream, byob, prototype);
        }
        let (_, owner, reader) = self.checked_body_stream(&Value::Object(stream), host)?;
        let Some(owner) = owner.filter(|&owner| !self.body_stream_locked(Some(owner), reader))
        else {
            return Err(type_error("ReadableStream is already locked."));
        };
        let reader = self.prepare_fetch_values(|runtime| {
            let reader = runtime.new_body_handle(
                Handle::Reader { stream: None, closed: 0, byob, iteration: None },
                None,
            )?;
            runtime.objects[reader].prototype = prototype;
            let body = runtime.buffered_body(owner);
            let live = body.live().map(|branch| {
                let (state, snapshot) = branch.download.snapshot();
                let closed = branch.ended || (matches!(state, DownloadState::Closed)
                    && branch.cursor == snapshot.as_ref().map_or(0, |bytes| bytes.bytes().len()));
                (branch.download.clone(), state, closed)
            });
            let error = body.buffered_error().or_else(|| body.live().and_then(|branch| branch.read_error));
            let already_closed = error.is_none() && live.as_ref()
                .map_or_else(|| body.buffered_ended(), |entry| entry.2);
            let closed = runtime.new_stream_reader_promise(already_closed)?;
            if let Some(reason) = error {
                runtime.mark_stream_closed_handled(closed);
                if let Err(error) = runtime.promise_settle(closed, Value::Object(reason), true) {
                    runtime.discard_unexposed_stream_promise(closed);
                    return Err(error);
                }
            } else if let Some((download, state, false)) = live {
                let result = (|| {
                    let rejection = match state {
                        DownloadState::Failed(reason) => Some(runtime.copy_value(&reason)?),
                        DownloadState::Refused => Some(Value::Undefined),
                        _ => None,
                    };
                    if let Some(reason) = rejection {
                        runtime.mark_stream_closed_handled(closed);
                        runtime.promise_settle(closed, reason, true)
                    } else {
                        download.add_waiter(
                            Waiter::new(owner.id(), closed, WaitKind::Closed),
                            runtime.limits.capacity.script_storage_bytes,
                        ).map_err(Fault::new)
                    }
                })();
                if let Err(error) = result {
                    runtime.discard_unexposed_stream_promise(closed);
                    return Err(error);
                }
            }
            runtime.objects[reader].fetch_body_stream.as_mut().unwrap().0 =
                Handle::Reader { stream: Some(stream), closed, byob, iteration: None };
            Ok(reader)
        })?;
        self.objects[stream].fetch_body_stream.as_mut().unwrap().0 = Handle::Stream {
            owner: Some(owner),
            reader: Some(reader),
        };
        Ok(Value::Object(reader))
    }

    fn buffered_reader_source(
        &self,
        stream: Option<usize>,
        host: &mut dyn Host,
    ) -> Result<Owner, Fault> {
        let stream =
            stream.ok_or_else(|| type_error("ReadableStream reader lock was released."))?;
        let (_, owner, _) = self.checked_body_stream(&Value::Object(stream), host)?;
        owner.ok_or_else(|| type_error("ReadableStream reader has no source."))
    }

    fn close_buffered_body(&mut self, owner: Owner, closed: Option<usize>) -> Result<(), Fault> {
        let result = closed.map_or(Ok(()), |promise| {
            self.promise_settle(promise, Value::Undefined, false)
        });
        if result.is_ok() || closed.is_some_and(|promise| !self.stream_promise_pending(promise)) {
            let backing = self.buffered_body_mut(owner).take();
            self.finish_buffered_proxy(owner);
            self.release_body_backing(backing)?;
        }
        result
    }

    fn read_buffered_body(&mut self, owner: Owner, host: &mut dyn Host) -> Result<Value, Fault> {
        let data = self.buffered_body(owner).buffered_read_data();
        let bytes = data.as_ref().map_or(&[][..], |(backing, cursor)| &backing[*cursor..]);
        let done = bytes.is_empty();
        let realm = self.active_realm;
        let value = if done {
            Value::Undefined
        } else {
            self.fetch_body_consume_bytes(bytes, realm, "bytes", host)?
        };
        self.new_body_read_result(value, done)
    }

    pub(super) fn new_body_read_result(&mut self, value: Value, done: bool) -> Result<Value, Fault> {
        let result = self.new_object(None)?;
        self.store_property(result, "value".into(), value, Some((true, true, true)))?;
        self.store_property(
            result,
            "done".into(),
            Value::Bool(done),
            Some((true, true, true)),
        )?;
        Ok(Value::Object(result))
    }

    fn run_buffered_read_or_cancel(
        &mut self,
        owner: Owner,
        closed: Option<usize>,
        read: bool,
        internal: bool,
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        if let Some(reason) = self.buffered_body(owner).buffered_error() {
            return self.rejected_native_operation(Fault::thrown(Value::Object(reason)));
        }
        self.prepare_buffered_proxy_finish(owner)?;
        if read
            && self
                .buffered_body(owner)
                .backing()
                .is_some_and(|b| !b.is_empty())
        {
            self.ensure_global_intrinsics("Uint8Array")?;
        }
        let marker = self.root_marker();
        let completion = (|| {
            let (objects, properties, values, binary) = (
                self.objects.checkpoint(),
                self.properties,
                self.value_bytes,
                self.retained_binary,
            );
            let (result, promise) = self.prepare_fetch_values(|runtime| {
                let result = if read {
                    runtime.read_buffered_body(owner, host)?
                } else {
                    Value::Undefined
                };
                runtime.push_transient_value(&result)?;
                let promise = runtime.new_stream_reader_promise(false)?;
                if internal {
                    runtime.mark_internal_stream_result(promise);
                }
                if let Err(error) = runtime.push_transient_value(&Value::Object(promise)) {
                    runtime.discard_unexposed_stream_promise(promise);
                    return Err(error);
                }
                Ok((result, promise))
            })?;
            let staged_properties = self.properties - properties;
            let staged_values = self.value_bytes - values;
            let staged_binary = self.retained_binary - binary;
            // Closing may queue existing reader.closed reactions. It creates no
            // JS identities or properties, and the result roots are admitted.
            if let Err(error) = self.close_buffered_body(owner, closed) {
                self.discard_unexposed_stream_promise(promise);
                self.objects.roll_back(&objects, &mut self.free_objects);
                self.properties -= staged_properties;
                self.value_bytes -= staged_values;
                self.retained_binary -= staged_binary;
                return Err(error);
            }
            self.resolve_stream_result(promise, result, host)?;
            let output = Value::Object(promise);
            self.pin_exported_value(&output);
            Ok(output)
        })();
        self.restore_root_marker(marker);
        completion
    }

    fn release_buffered_reader(
        &mut self,
        this: &Value,
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let (reader, stream, closed) = self.checked_body_reader(this)?;
        let Some(stream) = stream else {
            return Ok(Value::Undefined);
        };
        let Some(Handle::Reader { byob, .. }) = self.body_handle(reader) else { unreachable!() };
        let owner = self.buffered_reader_source(Some(stream), host)?;
        let realm = self.objects[reader].realm;
        self.with_intrinsic_realm(realm, |runtime| {
            let (closed, result) = if !runtime.stream_promise_pending(closed) {
                (
                    runtime.prepare_fetch_values(Self::new_released_stream_promise)?,
                    Ok(()),
                )
            } else {
                (closed, runtime.reject_handled_stream_promise(closed))
            };
            if result.is_err() && runtime.stream_promise_pending(closed) {
                return result.map(|()| Value::Undefined);
            }
            runtime.objects[reader]
                .fetch_body_stream
                .as_mut()
                .unwrap()
                .0 = Handle::Reader {
                stream: None,
                closed,
                byob,
                iteration: None,
            };
            runtime.objects[stream]
                .fetch_body_stream
                .as_mut()
                .unwrap()
                .0 = Handle::Stream {
                owner: Some(owner),
                reader: None,
            };
            if let Some(download) = runtime.buffered_body(owner).live().map(|branch| branch.download.clone()) {
                if let Err(error) = runtime.release_live_reader(owner.id(), &download) {
                    runtime.retire_live_download(&download);
                    host.retire_fetch_download(&download);
                    return Err(error);
                }
            }
            result.map(|()| Value::Undefined)
        })
    }

    fn blob_stream_source(&self, id: usize) -> Option<(blob_stream::Source, Option<usize>)> {
        match self.body_handle(id)? {
            Handle::BlobStream { source, reader } => Some((source, reader)),
            _ => None,
        }
    }

    fn set_blob_stream_source(
        &mut self,
        id: usize,
        source: blob_stream::Source,
        reader: Option<usize>,
    ) {
        self.objects[id].fetch_body_stream.as_mut().unwrap().0 =
            Handle::BlobStream { source, reader };
    }

    fn acquire_blob_reader(
        &mut self,
        stream: usize,
        source: blob_stream::Source,
        reader: Option<usize>,
        byob: bool,
        prototype: Option<Ordinary>,
    ) -> Result<Value, Fault> {
        if reader.is_some() {
            return Err(type_error("ReadableStream is already locked."));
        }
        let (reader, closed) = self.prepare_fetch_values(|runtime| {
            let reader = runtime.new_body_handle(
                Handle::Reader { stream: None, closed: 0, byob, iteration: None },
                None,
            )?;
            runtime.objects[reader].prototype = prototype;
            let closed = runtime.new_stream_reader_promise(matches!(source, blob_stream::Source::Closed))?;
            if let blob_stream::Source::Errored { reason } = source {
                runtime.mark_stream_closed_handled(closed);
                if let Err(error) = runtime.promise_settle(closed, reason.map_or(Value::Undefined, Value::Object), true) {
                    runtime.discard_unexposed_stream_promise(closed);
                    return Err(error);
                }
            }
            Ok((reader, closed))
        })?;
        self.objects[reader].fetch_body_stream.as_mut().unwrap().0 =
            Handle::Reader { stream: Some(stream), closed, byob, iteration: None };
        self.set_blob_stream_source(stream, source, Some(reader));
        Ok(Value::Object(reader))
    }

    fn release_blob_reader(
        &mut self,
        stream: usize,
        reader: usize,
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let (source, owner) = self.blob_stream_source(stream).unwrap();
        debug_assert_eq!(owner, Some(reader));
        let Some(Handle::Reader { closed, byob, .. }) = self.body_handle(reader) else { unreachable!() };
        let realm = self.objects[reader].realm;
        self.with_intrinsic_realm(realm, |runtime| {
            let (closed, result) = if runtime.stream_promise_pending(closed) {
                (closed, runtime.reject_handled_stream_promise(closed))
            } else {
                (runtime.prepare_fetch_values(Self::new_released_stream_promise)?, Ok(()))
            };
            if result.is_err() && runtime.stream_promise_pending(closed) {
                return result.map(|()| Value::Undefined);
            }
            runtime.set_blob_stream_source(stream, source, None);
            runtime.objects[reader].fetch_body_stream.as_mut().unwrap().0 =
                Handle::Reader { stream: None, closed, byob, iteration: None };
            if let Err(error) = result {
                runtime.retire_pending_blob_reads(reader);
                return Err(error);
            }
            runtime.settle_pending_blob_reads(reader, host, |_, _| Ok(()), |runtime, promise, _, _| {
                runtime.reject_blob_read_lock(promise)
            })?;
            Ok(Value::Undefined)
        })
    }

    fn reject_blob_read_lock(&mut self, promise: usize) -> Result<(), Fault> {
        self.with_promise_exception(type_error("ReadableStream reader lock was released."), |runtime, reason| {
            runtime.promise_settle(promise, reason, true)
        })
    }

    fn settled_blob_read(
        &mut self,
        realm: Option<usize>,
        source: blob_stream::Source,
        read: bool,
        internal: bool,
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        self.with_intrinsic_realm(realm, |runtime| {
            let (token, output) = runtime.new_unpublished_native_promise()?;
            let Value::Object(promise) = output else { unreachable!() };
            if internal {
                runtime.mark_internal_stream_result(promise);
            }
            let result = if let blob_stream::Source::Errored { reason } = source {
                runtime.promise_settle(promise, reason.map_or(Value::Undefined, Value::Object), true)
            } else if read {
                runtime.resolve_blob_read(promise, Value::Undefined, true, host)
            } else {
                runtime.promise_settle(promise, Value::Undefined, false)
            };
            if let Err(error) = result {
                runtime.retire_failed_fetch_promise(&token);
                return Err(error);
            }
            runtime.pin_exported_value(&output);
            Ok(output)
        })
    }

    fn cancel_blob_stream(
        &mut self,
        stream: usize,
        reader: Option<usize>,
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let (source, _) = self.blob_stream_source(stream).unwrap();
        let realm = self.objects[reader.unwrap_or(stream)].realm;
        let marker = self.root_marker();
        let cancelled = (|| {
            self.push_transient_root(Edge::Object(stream))?;
            if matches!(source, blob_stream::Source::Open { .. }) {
                self.set_blob_stream_source(stream, blob_stream::Source::Closed, reader);
                if let Some(reader) = reader {
                    let Some(Handle::Reader { closed, .. }) = self.body_handle(reader) else { unreachable!() };
                    let result = self.with_intrinsic_realm(realm, |runtime| {
                        runtime.settle_pending_blob_reads(reader, host, |runtime, _| {
                            runtime.promise_settle(closed, Value::Undefined, false)
                        }, |runtime, promise, _, host| runtime.resolve_blob_eof(promise, host))
                    });
                    if let Err(error) = result {
                        self.retire_blob_stream_after_refusal(stream, reader);
                        return Err(error);
                    }
                }
            }
            self.settled_blob_read(realm, source, false, false, host)
        })();
        self.restore_root_marker(marker);
        cancelled
    }

    fn resolve_blob_read(
        &mut self,
        promise: usize,
        value: Value,
        done: bool,
        host: &mut dyn Host,
    ) -> Result<(), Fault> {
        let marker = self.transient_marker();
        let settled = (|| {
            self.push_transient_root(Edge::Object(promise))?;
            let result = self.prepare_fetch_values(|runtime| {
                let result = runtime.new_body_read_result(value, done)?;
                runtime.push_transient_value(&result)?;
                Ok(result)
            })?;
            self.resolve_stream_result(promise, result, host)
        })();
        self.restore_transient_marker(marker);
        settled
    }

    fn resolve_blob_eof(&mut self, promise: usize, host: &mut dyn Host) -> Result<(), Fault> {
        self.resolve_blob_read(promise, Value::Undefined, true, host)
    }

    fn settle_blob_eof(
        &mut self, promise: usize, into: &mut Option<blob_stream::PullInto>, host: &mut dyn Host,
    ) -> Result<(), Fault> {
        if let Some(into) = into.take() {
            let marker = self.transient_marker();
            let result = match self.push_transient_root(Edge::Object(promise)) {
                Ok(()) => into.result(self, 0, true)
                    .and_then(|result| result.resolve(self, promise, host)),
                Err(error) => {
                    into.discard(self);
                    Err(error)
                }
            };
            self.restore_transient_marker(marker);
            result
        } else {
            self.resolve_blob_eof(promise, host)
        }
    }

    fn stream_read_minimum(&mut self, options: &Value, host: &mut dyn Host) -> Result<usize, Fault> {
        if matches!(options, Value::Undefined | Value::Null) {
            return Ok(1);
        }
        if Ordinary::from_value(options).is_none() && !matches!(options, Value::Host(_)) {
            return Err(type_error("BYOB read options must be a dictionary."));
        }
        let min = self.read_property(options, "min", host)?;
        if matches!(min, Value::Undefined) {
            return Ok(1);
        }
        let number = self.primitive_with_hint(min, false, host)?.script_number()?.trunc();
        if !number.is_finite() || !(0.0..=9_007_199_254_740_991.0).contains(&number) {
            return Err(type_error("BYOB minimum is outside the unsigned integer range."));
        }
        Ok(number as usize)
    }

    fn read_stream_into(
        &mut self, reader: usize, args: &[Value], host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let setup = (|| {
            let input = args.first().unwrap_or(&Value::Undefined);
            let view = self.read_into_view(input)?;
            let minimum = self.stream_read_minimum(args.get(1).unwrap_or(&Value::Undefined), host)?;
            // The options dictionary can synchronously release the lock or
            // detach the original buffer. Observe both before taking storage.
            self.validate_read_into_view(view)?;
            if minimum == 0 {
                return Err(type_error("BYOB minimum must be positive."));
            }
            if minimum > view.byte_length / view.element_size() {
                return Err(Fault::exception("RangeError", "BYOB minimum exceeds the view."));
            }
            let Some(Handle::Reader { stream: Some(stream), closed, byob: true, .. }) = self.body_handle(reader) else {
                return Err(type_error("ReadableStream BYOB reader has no stream lock."));
            };
            Ok((stream, closed, view, minimum))
        })();
        let (stream, closed, view, minimum) = match setup {
            Ok(setup) => setup,
            Err(error) => return self.rejected_native_operation(error),
        };
        let realm = self.objects[reader].realm;
        let Some((source, owner)) = self.blob_stream_source(stream) else {
            let owner = match self.buffered_reader_source(Some(stream), host) {
                Ok(owner) => owner,
                Err(error) => return self.rejected_native_operation(error),
            };
            return self.with_intrinsic_realm(realm, |runtime| {
                match owner {
                    Owner::Response(owner) if runtime.buffered_body(Owner::Response(owner)).live().is_some() => {
                        runtime.start_live_body_pull(owner, view, minimum, host)
                    }
                    _ => runtime.read_buffered_into(owner, closed, view, minimum, host),
                }
            });
        };
        debug_assert_eq!(owner, Some(reader));
        if let blob_stream::Source::Errored { .. } = source {
            return self.settled_blob_read(realm, source, true, false, host);
        }
        self.with_intrinsic_realm(realm, |runtime| {
            if matches!(source, blob_stream::Source::Open { .. }) {
                return runtime.queue_blob_read_into(stream, reader, view, minimum);
            }
            let (token, output) = runtime.new_unpublished_native_promise()?;
            let Value::Object(promise) = output else { unreachable!() };
            let mut into = Some(blob_stream::PullInto::take(runtime, view, minimum));
            if let Err(error) = runtime.settle_blob_eof(promise, &mut into, host) {
                runtime.retire_unpublished_native_promise(&token);
                return Err(error);
            }
            runtime.pin_exported_value(&output);
            Ok(output)
        })
    }

    fn read_buffered_into(
        &mut self, owner: Owner, closed: usize, view: binary_data::ReadIntoView, minimum: usize,
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        if let Some(reason) = self.buffered_body(owner).buffered_error() {
            return self.rejected_native_operation(Fault::thrown(Value::Object(reason)));
        }
        self.prepare_buffered_proxy_finish(owner)?;
        let marker = self.transient_marker();
        let (token, output) = self.new_unpublished_native_promise()?;
        let Value::Object(promise) = output else { unreachable!() };
        if let Err(error) = self.push_transient_root(Edge::Object(promise)) {
            self.discard_unpublished_native_promise(&token);
            self.restore_transient_marker(marker);
            return Err(error);
        }
        let into = blob_stream::PullInto::take(self, view, minimum);
        let result = self.complete_buffered_pull_into(owner, closed, promise, into, host);
        if result.is_ok() {
            self.pin_exported_value(&output);
        } else {
            self.retire_unpublished_native_promise(&token);
        }
        self.restore_transient_marker(marker);
        result.map(|()| output)
    }

    fn complete_buffered_pull_into(
        &mut self, owner: Owner, closed: usize, promise: usize, mut into: blob_stream::PullInto,
        host: &mut dyn Host,
    ) -> Result<(), Fault> {
        let data = self.buffered_body(owner).buffered_read_data();
        let input = data.as_ref().map_or(&[][..], |(backing, cursor)| &backing[*cursor..]);
        let available = input.len();
        let fill = into.fill_ready(self, available, |runtime, copied, chunk| {
            runtime.work(chunk.len())?;
            chunk.copy_from_slice(&input[copied..copied + chunk.len()]);
            Ok(())
        });
        // Drop the temporary shared snapshot before releasing the body's lease.
        drop(data);
        let (length, done) = match fill {
            Ok(range) => range,
            Err(error) => {
                into.discard(self);
                return self.with_promise_exception(error, |runtime, reason| {
                    let Value::Object(id) = reason else { unreachable!("Native view error has an object reason") };
                    runtime.fail_buffered_pull_into(owner, closed, id)?;
                    runtime.promise_settle(promise, Value::Object(id), true)
                });
            }
        };
        let prepared = into.result(self, length, done)?;
        if length == available {
            if let Err(error) = self.close_buffered_body(owner, Some(closed)) {
                prepared.discard(self);
                return Err(error);
            }
        } else {
            self.buffered_body_mut(owner).advance_buffered_read(length);
        }
        prepared.resolve(self, promise, host)
    }

    fn fail_buffered_pull_into(&mut self, owner: Owner, closed: usize, reason: usize) -> Result<(), Fault> {
        self.mark_stream_closed_handled(closed);
        let settled = self.promise_settle(closed, Value::Object(reason), true);
        // A refusal before the promise changes state leaves the source
        // available. A reaction refusal after commitment still ends it.
        if settled.is_err() && self.stream_promise_pending(closed) {
            return settled;
        }
        let backing = self.buffered_body_mut(owner).fail_buffered_read(reason);
        self.finish_buffered_proxy(owner);
        self.release_body_backing(backing)?;
        settled
    }

    fn error_blob_stream(
        &mut self,
        stream: usize,
        reader: usize,
        closed: usize,
        promise: usize,
        error: Fault,
        host: &mut dyn Host,
    ) -> Result<(), Fault> {
        // A resource refusal still retires the source and any pending reads.
        self.set_blob_stream_source(stream, blob_stream::Source::Errored { reason: None }, Some(reader));
        self.mark_stream_closed_handled(closed);
        if error.exception.is_none() {
            let _ = self.promise_settle_admitted(closed, Value::Undefined, true);
            self.retire_pending_blob_reads(reader);
            return Err(error);
        }
        self.with_promise_exception(error, |runtime, reason| {
            let Value::Object(reason_id) = reason else { unreachable!("Blob read produces native exceptions") };
            runtime.set_blob_stream_source(stream, blob_stream::Source::Errored { reason: Some(reason_id) }, Some(reader));
            runtime.settle_pending_blob_reads(reader, host, |runtime, _| {
                runtime.promise_settle(closed, Value::Object(reason_id), true)?;
                runtime.promise_settle(promise, Value::Object(reason_id), true)
            }, |runtime, promise, _, _| {
                runtime.promise_settle(promise, Value::Object(reason_id), true)
            })
        })
    }

    pub(super) fn retire_blob_stream_after_refusal(&mut self, stream: usize, reader: usize) {
        if let Some((source, Some(owner))) = self.blob_stream_source(stream) {
            if owner == reader {
                let Some(Handle::Reader { closed, .. }) = self.body_handle(reader) else { unreachable!() };
                if matches!(source, blob_stream::Source::Open { .. }) || self.stream_promise_pending(closed) {
                    self.set_blob_stream_source(stream, blob_stream::Source::Errored { reason: None }, Some(reader));
                    self.mark_stream_closed_handled(closed);
                    let _ = self.promise_settle_admitted(closed, Value::Undefined, true);
                }
            }
        }
        self.retire_pending_blob_reads(reader);
    }

    pub(super) fn complete_blob_stream_read(
        &mut self,
        stream: usize,
        reader: usize,
        promise: usize,
        into: &mut Option<blob_stream::PullInto>,
        host: &mut dyn Host,
    ) -> Result<(), Fault> {
        for id in [stream, reader, promise] {
            self.push_transient_root(Edge::Object(id))?;
        }
        let realm = self.objects[promise].realm;
        self.with_intrinsic_realm(realm, |runtime| {
            let (source, owner) = runtime.blob_stream_source(stream).unwrap();
            if owner != Some(reader) {
                return runtime.reject_blob_read_lock(promise);
            }
            let blob_stream::Source::Open { blob, offset } = source else {
                return match source {
                    blob_stream::Source::Closed => runtime.settle_blob_eof(promise, into, host),
                    blob_stream::Source::Errored { reason } => {
                        runtime.promise_settle(promise, reason.map_or(Value::Undefined, Value::Object), true)
                    }
                    _ => unreachable!(),
                };
            };
            let Some(Handle::Reader { closed, .. }) = runtime.body_handle(reader) else { unreachable!() };
            if let Some(request) = into.take() {
                let mut request = request;
                let (length, done, next) = match request.copy_from(runtime, blob, offset) {
                    Ok(copied) => copied,
                    Err(error) => {
                        request.discard(runtime);
                        return runtime.error_blob_stream(stream, reader, closed, promise, error, host);
                    }
                };
                let prepared = match request.result(runtime, length, done) {
                    Ok(prepared) => prepared,
                    Err(error) => return runtime.error_blob_stream(stream, reader, closed, promise, error, host),
                };
                runtime.set_blob_stream_source(stream, next, Some(reader));
                if !matches!(next, blob_stream::Source::Closed) {
                    return prepared.resolve(runtime, promise, host);
                }
                let mut staged = Some(prepared);
                let settled = runtime.settle_pending_blob_reads(reader, host, |runtime, host| {
                    runtime.promise_settle(closed, Value::Undefined, false)?;
                    staged.take().unwrap().resolve(runtime, promise, host)
                }, Self::settle_blob_eof);
                if let Some(prepared) = staged {
                    prepared.discard(runtime);
                }
                return settled;
            }
            let prepared = runtime.ensure_global_intrinsics("Uint8Array").and_then(|()| {
                runtime.prepare_fetch_values(|runtime| {
                    let (value, done, next) = runtime.read_blob_stream_chunk(blob, offset)?;
                    let result = runtime.new_body_read_result(value, done)?;
                    runtime.push_transient_value(&result)?;
                    Ok((result, next))
                })
            });
            match prepared {
                Ok((result, next)) => {
                    runtime.set_blob_stream_source(stream, next, Some(reader));
                    if matches!(next, blob_stream::Source::Closed) {
                        runtime.settle_pending_blob_reads(reader, host, |runtime, host| {
                            runtime.promise_settle(closed, Value::Undefined, false)?;
                            runtime.resolve_stream_result(promise, result, host)
                        }, Self::settle_blob_eof)
                    } else {
                        runtime.resolve_stream_result(promise, result, host)
                    }
                }
                Err(error) => runtime.error_blob_stream(stream, reader, closed, promise, error, host),
            }
        })
    }

    fn blob_stream_operation(
        &mut self,
        stream: usize,
        operation: Op,
        this: &Value,
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let (source, reader) = self.blob_stream_source(stream).unwrap();
        match operation {
            Op::Locked => Ok(Value::Bool(reader.is_some())),
            Op::CancelStream if reader.is_some() => {
                self.rejected_native_operation(type_error("Cannot cancel a locked ReadableStream."))
            }
            Op::CancelStream | Op::CancelReader => self.cancel_blob_stream(stream, reader, host),
            Op::Closed => self.checked_body_reader(this).map(|(_, _, closed)| Value::Object(closed)),
            Op::Release => self.release_blob_reader(stream, reader.unwrap(), host),
            Op::Read | Op::ReadInternal if matches!(source, blob_stream::Source::Open { .. }) => {
                let reader = reader.unwrap();
                let realm = self.objects[reader].realm;
                self.with_intrinsic_realm(realm, |runtime| runtime.queue_blob_stream_read(stream, reader, matches!(operation, Op::ReadInternal)))
            }
            Op::Read | Op::ReadInternal => {
                let realm = self.objects[reader.unwrap()].realm;
                self.settled_blob_read(realm, source, true, matches!(operation, Op::ReadInternal), host)
            }
            Op::StreamConstructor | Op::ControllerConstructor | Op::ControllerDesiredSize | Op::ControllerEnqueue
            | Op::ControllerClose | Op::ControllerError | Op::ReaderConstructor(_) | Op::GetReader
            | Op::ReadInto | Op::Values | Op::PipeTo | Op::PipeThrough | Op::Tee | Op::IteratorIdentity | Op::IteratorNext | Op::IteratorReturn => {
                unreachable!("Reader acquisition and BYOB reads are dispatched separately")
            }
        }
    }

    pub(super) fn fetch_body_stream_builtin(
        &mut self,
        operation: Op,
        args: &[Value],
        this: Value,
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        match operation {
            Op::ReaderConstructor(_) => return Err(type_error("ReadableStream reader constructors require new.")),
            Op::StreamConstructor => return Err(type_error("ReadableStream requires new.")),
            Op::ControllerConstructor => return Err(type_error("Illegal ReadableStreamDefaultController constructor.")),
            Op::ControllerDesiredSize | Op::ControllerEnqueue | Op::ControllerClose | Op::ControllerError => {
                return self.readable_default_controller_builtin(operation, args, this, host);
            }
            _ => {}
        }
        if matches!(operation, Op::GetReader) {
            return self.get_stream_reader(&this, args.first().unwrap_or(&Value::Undefined), host);
        }
        match operation {
            Op::Values => return self.create_stream_iterator(&this, args, host),
            Op::Tee => return self.start_default_stream_tee(&this, host),
            Op::PipeTo | Op::PipeThrough => {
                let marker = self.transient_marker();
                let outcome = self.stream_pipe_builtin(operation, this, args, host);
                self.restore_transient_marker(marker);
                return outcome;
            }
            Op::IteratorIdentity => return Ok(this),
            Op::IteratorNext | Op::IteratorReturn => {
                return self.stream_iterate(this, operation, args, host);
            }
            _ => {}
        }
        if matches!(operation, Op::ReadInto) {
            if let Value::Object(id) = this {
                if matches!(self.body_handle(id), Some(Handle::Reader { byob: true, .. })) {
                    return self.read_stream_into(id, args, host);
                }
            }
            return self.rejected_native_operation(type_error("BYOB read requires a genuine BYOB reader."));
        }
        if let Value::Object(id) = this {
            if matches!(operation, Op::Read) && matches!(self.body_handle(id), Some(Handle::Reader { byob: true, .. })) {
                return self.rejected_native_operation(type_error("Default read requires a genuine default reader."));
            }
            let stream = match (operation, self.body_handle(id)) {
                (Op::Locked | Op::CancelStream, Some(Handle::BlobStream { .. } | Handle::ScriptStream { .. })) => Some(id),
                (Op::Closed | Op::Release | Op::Read | Op::ReadInternal | Op::CancelReader, Some(Handle::Reader { stream, .. })) => stream,
                _ => None,
            };
            if let Some(stream) = stream {
                if self.blob_stream_source(stream).is_some() {
                    return self.blob_stream_operation(stream, operation, &this, host);
                }
                if matches!(self.body_handle(stream), Some(Handle::ScriptStream { .. })) {
                    return self.programmable_stream_operation(stream, operation, args, id, host);
                }
            }
        }
        match operation {
            Op::ReadInto => unreachable!("BYOB reads were dispatched above"),
            Op::Locked => {
                let (_, owner, reader) = self.checked_body_stream(&this, host)?;
                Ok(Value::Bool(self.body_stream_locked(owner, reader)))
            }
            Op::StreamConstructor | Op::ControllerConstructor | Op::ControllerDesiredSize | Op::ControllerEnqueue
            | Op::ControllerClose | Op::ControllerError | Op::ReaderConstructor(_) | Op::GetReader
            | Op::Values | Op::PipeTo | Op::PipeThrough | Op::Tee | Op::IteratorIdentity | Op::IteratorNext | Op::IteratorReturn => unreachable!("Stream and reader binding was dispatched above"),
            Op::Closed => {
                let (_, stream, closed) = self.checked_body_reader(&this)?;
                if stream.is_some() {
                    self.buffered_reader_source(stream, host)?;
                }
                Ok(Value::Object(closed))
            }
            Op::Release => self.release_buffered_reader(&this, host),
            Op::CancelStream | Op::CancelReader | Op::Read | Op::ReadInternal => {
                let source = (|| {
                    if matches!(operation, Op::CancelStream) {
                        let (_, owner, reader) = self.checked_body_stream(&this, host)?;
                        let Some(owner) =
                            owner.filter(|&owner| !self.body_stream_locked(Some(owner), reader))
                        else {
                            return Err(type_error("Cannot cancel a locked ReadableStream."));
                        };
                        return Ok((owner, None));
                    }
                    let (_, stream, closed) = self.checked_body_reader(&this)?;
                    let owner = self.buffered_reader_source(stream, host)?;
                    Ok((owner, Some(closed)))
                })();
                match source {
                    Ok((Owner::Response(owner), _))
                        if self.buffered_body(Owner::Response(owner)).live().is_some() =>
                    {
                        if matches!(operation, Op::Read | Op::ReadInternal) {
                            if let Some(reason) = self.buffered_body(Owner::Response(owner)).live().unwrap().read_error {
                                return self.rejected_native_operation(Fault::thrown(Value::Object(reason)));
                            }
                            let read = if matches!(operation, Op::ReadInternal) {
                                WaitKind::InternalRead
                            } else {
                                WaitKind::Read
                            };
                            self.start_live_body_operation(owner, read, host)
                        } else {
                            self.cancel_live_body(owner, host)
                        }
                    }
                    Ok((owner, closed)) => self.run_buffered_read_or_cancel(
                        owner,
                        closed,
                        matches!(operation, Op::Read | Op::ReadInternal),
                        matches!(operation, Op::ReadInternal),
                        host,
                    ),
                    Err(error) => self.rejected_native_operation(error),
                }
            }
        }
    }
}
