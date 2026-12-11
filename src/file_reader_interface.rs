//! Window FileReader interface and operation names shared with the document host.
use super::blob_stream::{ReadAll, WholeRead};
use super::{Declaration, Exception, Fault, Function, Host, Ordinary, Runtime, Value};
use std::time::{Duration, Instant};

pub(crate) const INTERFACE: &str = "FileReader";
pub(crate) const READ_ARRAY_BUFFER: &str = "\0FileReader.call.readAsArrayBuffer";
const READ_BINARY_STRING: &str = "\0FileReader.call.readAsBinaryString";
const READ_TEXT: &str = "\0FileReader.call.readAsText";
const READ_DATA_URL: &str = "\0FileReader.call.readAsDataURL";
pub(crate) const ABORT: &str = "\0FileReader.call.abort";
pub(crate) const EMPTY: u8 = 0;
pub(crate) const LOADING: u8 = 1;
pub(crate) const DONE: u8 = 2;

const HANDLERS: &[(&str, &str, &str)] = &[
    ("onloadstart", "\0FileReader.get.onloadstart", "\0FileReader.set.onloadstart"),
    ("onprogress", "\0FileReader.get.onprogress", "\0FileReader.set.onprogress"),
    ("onload", "\0FileReader.get.onload", "\0FileReader.set.onload"),
    ("onabort", "\0FileReader.get.onabort", "\0FileReader.set.onabort"),
    ("onerror", "\0FileReader.get.onerror", "\0FileReader.set.onerror"),
    ("onloadend", "\0FileReader.get.onloadend", "\0FileReader.set.onloadend"),
];

pub(crate) fn getter(operation: &str) -> Option<&str> {
    operation.strip_prefix("\0FileReader.get.")
}

pub(crate) fn read_operation(operation: &str) -> bool {
    matches!(operation, READ_ARRAY_BUFFER | READ_BINARY_STRING | READ_TEXT | READ_DATA_URL)
}

pub(crate) fn handler_setter(operation: &str) -> Option<&'static str> {
    HANDLERS.iter().find_map(|&(name, _, setter)| (setter == operation).then_some(name))
}

enum State {
    Loading,
    Done,
    Result(usize),
    Text(String),
    Error(usize),
}

pub(super) struct Reader {
    serial: u64,
    total: usize,
    state: State,
}

impl Reader {
    pub(super) fn completed_object(&self) -> Option<usize> {
        match self.state {
            State::Result(id) | State::Error(id) => Some(id),
            _ => None,
        }
    }
}

enum Phase {
    Start,
    Copy,
    Finish,
}

pub(super) struct FileRead {
    pub(super) ticket: u64,
    pub(super) serial: u64,
    pub(super) backing: usize,
    pub(super) read: ReadAll,
    target: u32,
    window: u32,
    realm: Option<usize>,
    total: usize,
    phase: Phase,
    last_progress: Instant,
}

impl Runtime {
    pub(super) fn call_file_reader(
        &mut self, target: u32, operation: &str, args: &[Value], host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let window = host.file_reader_owner(target)
            .ok_or_else(|| Fault::exception("TypeError", "FileReader method requires a genuine FileReader."))?;
        let Some(Ordinary::Object(backing)) = self.symbol_backing(&Value::Host(target), host)? else {
            return Err(Fault::new("FileReader native storage is unavailable."));
        };
        let realm = self.window_realms.get(&window).copied().flatten();
        match operation {
            READ_ARRAY_BUFFER | READ_BINARY_STRING | READ_TEXT | READ_DATA_URL => {
                let Some(Value::Object(blob)) = args.first() else {
                    return Err(Fault::exception("TypeError", "FileReader requires a Blob or File."));
                };
                let data = self.object(*blob)?.blob.as_ref()
                    .ok_or_else(|| Fault::exception("TypeError", "FileReader requires a Blob or File."))?;
                let total = data.bytes().len();
                // Web IDL converts the optional label before the read operation checks
                // state. Conversion can run author code and start or abort a read.
                let output = match operation {
                    READ_ARRAY_BUFFER => WholeRead::ArrayBuffer,
                    READ_BINARY_STRING => WholeRead::BinaryString,
                    READ_DATA_URL => WholeRead::DataUrl,
                    READ_TEXT => WholeRead::FileText(self.file_read_encoding(args.get(1), host)?),
                    _ => unreachable!(),
                };
                if !host.file_reader_window_active(window)
                    || self.objects[backing].file_reader.as_ref().is_some_and(|reader| matches!(reader.state, State::Loading))
                {
                    let error = self.native_dom_exception("InvalidStateError", "FileReader cannot start another read.")?;
                    return Err(Fault::thrown(error));
                }
                let bytes = std::mem::size_of::<Reader>();
                let new_reader = self.objects[backing].file_reader.is_none();
                if new_reader {
                    self.fetch_body_room(bytes)?;
                    self.value_bytes += bytes;
                }
                let ticket = match self.reserve_file_read() {
                    Ok(ticket) => ticket,
                    Err(error) => {
                        if new_reader { self.value_bytes -= bytes; }
                        return Err(error);
                    }
                };
                let reader = Reader { serial: ticket, total, state: State::Loading };
                self.clear_file_reader_text(backing);
                match &mut self.objects[backing].file_reader {
                    Some(prior) => **prior = reader,
                    slot @ None => *slot = Some(Box::new(reader)),
                }
                self.push_file_read(FileRead {
                    ticket, serial: ticket, backing, target, window, realm, total,
                    read: ReadAll::new(*blob, output), phase: Phase::Start,
                    last_progress: Instant::now(),
                });
                Ok(Value::Undefined)
            }
            ABORT => {
                let Some(reader) = self.objects[backing].file_reader.as_deref() else {
                    return Ok(Value::Undefined);
                };
                match reader.state {
                    State::Loading => {
                        let (serial, total) = (reader.serial, reader.total);
                        self.prepare_file_read_abort()?;
                        self.objects[backing].file_reader.as_mut().unwrap().state = State::Done;
                        let loaded = self.retire_file_read(serial);
                        self.send_file_reader_terminal(backing, serial, target, window, "abort", (loaded, total), host)?;
                    }
                    State::Result(_) | State::Text(_) => {
                        self.clear_file_reader_text(backing);
                        self.objects[backing].file_reader.as_mut().unwrap().state = State::Done;
                    }
                    _ => {}
                }
                Ok(Value::Undefined)
            }
            _ => {
                let reader = self.objects[backing].file_reader.as_deref();
                let value = match (getter(operation), reader.map(|record| &record.state)) {
                    (Some("readyState"), None) => Value::Number(f64::from(EMPTY)),
                    (Some("readyState"), Some(State::Loading)) => Value::Number(f64::from(LOADING)),
                    (Some("readyState"), Some(_)) => Value::Number(f64::from(DONE)),
                    (Some("result"), Some(State::Result(id))) |
                    (Some("error"), Some(State::Error(id))) => Value::Object(*id),
                    (Some("result"), Some(State::Text(text))) => {
                        return self.copy_file_reader_text(backing, text.len());
                    }
                    _ => Value::Null,
                };
                Ok(value)
            }
        }
    }

    fn file_read_encoding(
        &mut self, argument: Option<&Value>, host: &mut dyn Host,
    ) -> Result<Option<&'static str>, Fault> {
        let converted;
        let primitive = match argument {
            Some(value @ (Value::Object(_) | Value::Host(_) | Value::Function(_))) => {
                let value = self.copy_value(value)?;
                converted = self.primitive_with_hint(value, true, host)?;
                &converted
            }
            Some(value) => value,
            None => return Ok(None),
        };
        primitive.primitive()?;
        // The remaining primitives stringify to spellings outside Encoding's
        // label table. StringUnits necessarily contains an unpaired surrogate.
        if let Value::String(label) = primitive {
            self.work(label.len())?;
            return Ok(self.file_encoding_label(label)?.map(crate::text_codec::Encoding::name));
        }
        Ok(None)
    }

    fn clear_file_reader_text(&mut self, backing: usize) {
        if let Some(reader) = &mut self.objects[backing].file_reader {
            if let State::Text(text) = &reader.state {
                self.value_bytes -= text.capacity();
                reader.state = State::Done;
            }
        }
    }

    pub(crate) fn retire_file_reader_results(&mut self, handles: impl IntoIterator<Item = u32>) {
        // Only irreversible document retirement releases completed results.
        // A saved FileReader can still expose its result after its frame detaches.
        for handle in handles {
            if let Some(&backing) = self.host_objects.get(&handle) {
                self.clear_file_reader_text(backing);
            }
        }
    }

    fn copy_file_reader_text(&mut self, backing: usize, length: usize) -> Result<Value, Fault> {
        self.work(length)?;
        self.fetch_body_room(length)?;
        let mut copy = String::new();
        copy.try_reserve_exact(length)
            .map_err(|_| Fault::new("Could not copy the FileReader result."))?;
        self.fetch_body_room(copy.capacity())?;
        let State::Text(text) = &self.objects[backing].file_reader.as_ref().unwrap().state else {
            unreachable!("FileReader string result is unchanged during a native copy")
        };
        copy.push_str(text);
        Ok(Value::String(copy))
    }

    fn file_read_current(&self, backing: usize, serial: u64) -> bool {
        self.objects[backing].file_reader.as_ref().is_some_and(|reader| reader.serial == serial)
    }

    pub(super) fn discard_file_read(&mut self, task: FileRead) {
        self.discard_whole_blob_read(task.read);
        if self.file_read_current(task.backing, task.serial) {
            self.objects[task.backing].file_reader.as_mut().unwrap().state = State::Done;
        }
    }

    fn send_file_reader_event(
        &mut self, target: u32, name: &'static str, (loaded, total): (usize, usize), host: &mut dyn Host,
    ) -> Result<(), Fault> {
        let token = host.begin_file_reader_event(target, name, loaded, total).map_err(Fault::new)?;
        let mut observed = false;
        let queued = self.call_depth == 0 && self.eval_depth == 0;
        self.dispatch_event_callbacks_in_job(token, host, None, Some((None, &mut observed)), queued)
            .map(|_| ())
    }

    fn send_file_reader_terminal(
        &mut self, backing: usize, serial: u64, target: u32, window: u32, name: &'static str,
        progress: (usize, usize), host: &mut dyn Host,
    ) -> Result<(), Fault> {
        if host.file_reader_window_active(window) {
            self.send_file_reader_event(target, name, progress, host)?;
            if self.file_read_current(backing, serial) && host.file_reader_window_active(window) {
                self.send_file_reader_event(target, "loadend", progress, host)?;
            }
        }
        Ok(())
    }

    pub(super) fn complete_file_read(&mut self, mut task: FileRead, host: &mut dyn Host) -> Result<(), Fault> {
        if !self.file_read_current(task.backing, task.serial) || !host.file_reader_window_active(task.window) {
            self.discard_file_read(task);
            return Ok(());
        }
        match task.phase {
            Phase::Start | Phase::Copy => match self.check_execution_time().and_then(|()| self.append_whole_blob_chunk(&mut task.read)) {
                Ok(exhausted) => {
                    let start = matches!(task.phase, Phase::Start);
                    task.phase = if exhausted { Phase::Finish } else { Phase::Copy };
                    let progress = task.read.loaded() != 0 &&
                        task.last_progress.elapsed() >= Duration::from_millis(50);
                    if progress { task.last_progress = Instant::now(); }
                    let event = if start { Some("loadstart") } else { progress.then_some("progress") };
                    self.continue_file_read(task, event, host)
                }
                Err(error) => {
                    let (backing, serial, target, window, realm, progress) =
                        (task.backing, task.serial, task.target, task.window, task.realm, (task.read.loaded(), task.total));
                    self.discard_file_read(task);
                    self.finish_file_reader_result(backing, serial, target, window, realm, progress, Err(error), host)
                }
            },
            Phase::Finish => {
                let (backing, serial, target, window, realm, progress) =
                    (task.backing, task.serial, task.target, task.window, task.realm, (task.read.loaded(), task.total));
                let mut read = Some(task.read);
                self.objects[backing].file_reader.as_mut().unwrap().state = State::Done;
                let result = self.with_intrinsic_realm(realm, |runtime| {
                    runtime.check_execution_time()?;
                    runtime.finish_whole_blob_read(read.take().unwrap())
                });
                if let Some(read) = read { self.discard_whole_blob_read(read); }
                self.finish_file_reader_result(backing, serial, target, window, realm, progress, result, host)
            }
        }
    }

    fn continue_file_read(
        &mut self, mut task: FileRead, event: Option<&'static str>, host: &mut dyn Host,
    ) -> Result<(), Fault> {
        let ticket = match self.reserve_file_read() {
            Ok(ticket) => ticket,
            Err(error) => {
                self.discard_file_read(task);
                return Err(error);
            }
        };
        let (backing, target, serial) = (task.backing, task.target, task.serial);
        let loaded = if event == Some("loadstart") { 0 } else { task.read.loaded() };
        let progress = (loaded, task.total);
        task.ticket = ticket;
        self.push_file_read(task);
        let event_result = event.map_or(Ok(()), |name| self.send_file_reader_event(target, name, progress, host));
        if event_result.is_err() && self.file_read_current(backing, serial) {
            self.retire_file_read(serial);
            self.objects[backing].file_reader.as_mut().unwrap().state = State::Done;
        }
        event_result
    }

    fn finish_file_reader_result(
        &mut self, backing: usize, serial: u64, target: u32, window: u32, realm: Option<usize>,
        progress: (usize, usize), result: Result<Value, Fault>, host: &mut dyn Host,
    ) -> Result<(), Fault> {
        let (event, state) = match result {
            Ok(Value::Object(id)) => ("load", State::Result(id)),
            Ok(Value::String(text)) => {
                self.fetch_body_room(text.capacity())?;
                self.value_bytes += text.capacity();
                ("load", State::Text(text))
            }
            Ok(_) => unreachable!("FileReader result type"),
            Err(mut error) => {
                let Some(exception) = error.exception.take() else { return Err(error); };
                let value = self.with_intrinsic_realm(realm, |runtime| match *exception {
                    Exception::Value(Value::Object(id)) if runtime.objects[id].dom_exception.is_some() => Ok(Value::Object(id)),
                    Exception::Value(_) => Err(Fault::new("FileReader received an invalid native error.")),
                    Exception::Error(kind) => runtime.native_dom_exception(kind, &error.message),
                })?;
                let Value::Object(id) = value else {
                    return Err(Fault::new("FileReader could not materialize the read exception."));
                };
                ("error", State::Error(id))
            }
        };
        self.objects[backing].file_reader.as_mut().unwrap().state = state;
        self.send_file_reader_terminal(backing, serial, target, window, event, progress, host)
    }

    pub(crate) fn define_file_reader_interface(&mut self, window: u32) -> Result<(), String> {
        let marker = self.inhibit_transient_collection();
        let result = (|| {
            let parent = self.native_constructor_prototypes[&(window, "EventTarget")];
            let parent_constructor = self.get_property(parent, "constructor")?;
            let allocation = self.allocate_host_function_with_length(window, INTERFACE, 0)
                .map_err(Fault::new)?;
            if let Some(Function::Host { constructible, .. }) = self.functions.get_mut(allocation.id) {
                *constructible = true;
            }
            let constructor = Value::Function(allocation.id);
            let properties = self.function_properties[allocation.id];
            let prototype = self.new_object(None)?;
            self.objects[properties].prototype = Ordinary::from_value(&parent_constructor);
            self.objects[prototype].prototype = Some(Ordinary::Object(parent));
            self.store_property(properties, "prototype".into(), Value::Object(prototype), Some((false, false, false)))?;
            self.store_property(prototype, "constructor".into(), constructor.clone(), Some((false, true, true)))?;
            self.store_symbol_property(
                prototype, self.symbol_to_string_tag.unwrap(), Value::String(INTERFACE.into()),
                Some((false, false, true)),
            )?;
            for (name, state) in [("EMPTY", EMPTY), ("LOADING", LOADING), ("DONE", DONE)] {
                for object in [prototype, properties] {
                    self.store_property(object, name.into(), Value::Number(f64::from(state)), Some((true, false, false)))?;
                }
            }
            for (name, get) in [
                ("readyState", "\0FileReader.get.readyState"),
                ("result", "\0FileReader.get.result"),
                ("error", "\0FileReader.get.error"),
            ] {
                self.define_host_attribute(prototype, window, name, get, None)?;
            }
            for &(name, get, set) in HANDLERS {
                self.define_host_attribute(prototype, window, name, get, Some(set))?;
            }
            for (name, operation) in [
                ("readAsArrayBuffer", READ_ARRAY_BUFFER),
                ("readAsBinaryString", READ_BINARY_STRING),
                ("readAsText", READ_TEXT),
                ("readAsDataURL", READ_DATA_URL),
            ] {
                self.deferred_host_method(prototype, window, name, operation, 1)?;
            }
            self.deferred_host_method(prototype, window, "abort", ABORT, 0)?;
            self.native_constructor_prototypes.insert((window, INTERFACE), prototype);
            self.put_binding(self.global_environment, INTERFACE.into(), Some(constructor), Declaration::Var, false)?;
            self.global_attributes.insert(INTERFACE.into(), (false, true, true));
            Ok(())
        })();
        self.restore_transient_marker(marker);
        result.map_err(Fault::display)
    }
}
