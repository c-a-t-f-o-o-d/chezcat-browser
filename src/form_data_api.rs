//! Native FormData entry lists. This layer grants neither file nor network access.
//! https://xhr.spec.whatwg.org/#interface-formdata
//! https://html.spec.whatwg.org/multipage/form-control-infrastructure.html#create-an-entry
use super::function_reachability::Edge;
use super::{Builtin, Declaration, Fault, Function, Host, Ordinary, Runtime, Value};

#[path = "multipart_form_data.rs"]
mod multipart;

#[path = "multipart_form_data_upload.rs"]
mod multipart_upload;

pub(super) const FORM_PARSE_BATCH: usize = 4096;

#[derive(Clone, Copy)]
enum EntryListUse {
    Constructor,
    ScriptSubmit,
    UserSubmit,
}

#[derive(Default)]
pub(super) struct Roots {
    prototype: Option<usize>,
    iterator_prototype: Option<usize>,
}

impl Roots {
    pub(super) fn reachability_edges(&self, add: &mut impl FnMut(Edge)) {
        for id in [self.prototype, self.iterator_prototype].into_iter().flatten() {
            add(Edge::Object(id));
        }
    }
}

enum EntryValue {
    Text(String),
    File(usize),
}

struct Entry {
    name: String,
    value: EntryValue,
}

impl Entry {
    fn text_storage(&self) -> usize {
        let value = match &self.value {
            EntryValue::Text(text) => text.capacity(),
            EntryValue::File(_) => 0,
        };
        self.name.capacity().saturating_add(value)
    }
}

#[derive(Clone, Copy)]
enum Iteration {
    Keys,
    Values,
    Entries,
}

enum State {
    Entries(Vec<Entry>),
    Iterator {
        source: usize,
        index: usize,
        kind: Iteration,
    },
}

pub(super) struct Data(State);

impl Data {
    pub(super) fn is_entry_list(&self) -> bool {
        matches!(self.0, State::Entries(_))
    }

    pub(super) fn reachability_cost(&self) -> usize {
        match &self.0 {
            State::Entries(entries) => entries.len(),
            State::Iterator { .. } => 1,
        }
    }

    pub(super) fn reachability_edges(&self, add: &mut impl FnMut(Edge)) {
        match &self.0 {
            State::Entries(entries) => {
                for entry in entries {
                    if let EntryValue::File(id) = entry.value {
                        add(Edge::Object(id));
                    }
                }
            }
            State::Iterator { source, .. } => add(Edge::Object(*source)),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Op {
    Constructor,
    Append,
    Set,
    Delete,
    Get,
    GetAll,
    Has,
    Keys,
    Values,
    Entries,
    ForEach,
    Next,
}

impl Op {
    pub(super) fn arity(self) -> usize {
        match self {
            Self::Append | Self::Set => 2,
            Self::Delete | Self::Get | Self::GetAll | Self::Has | Self::ForEach => 1,
            _ => 0,
        }
    }
}

fn invalid(message: &str) -> Fault {
    Fault::exception("TypeError", message)
}

fn overflow() -> Fault {
    Fault::new("FormData entry storage size overflow.")
}

impl Runtime {
    pub(super) fn initialize_form_data_api(&mut self) -> Result<(), Fault> {
        let prototype = self.new_object(None)?;
        let iterator_prototype = self.new_object(None)?;
        self.form_data_roots.prototype = Some(prototype);
        self.form_data_roots.iterator_prototype = Some(iterator_prototype);
        self.objects[iterator_prototype].prototype =
            self.collection_roots.iterator_prototype.map(Ordinary::Object);

        let constructor = self.native_function(Builtin::FormData(Op::Constructor), "FormData")?;
        self.put_binding(
            self.global_environment, "FormData".into(), Some(constructor), Declaration::Var, false,
        )?;
        self.constructor_prototype("FormData", Value::Object(prototype))?;
        for (name, operation) in [
            ("append", Op::Append),
            ("set", Op::Set),
            ("delete", Op::Delete),
            ("get", Op::Get),
            ("getAll", Op::GetAll),
            ("has", Op::Has),
            ("keys", Op::Keys),
            ("values", Op::Values),
            ("entries", Op::Entries),
            ("forEach", Op::ForEach),
        ] {
            let method = self.native_function(Builtin::FormData(operation), name)?;
            if matches!(operation, Op::Entries) {
                self.store_symbol_property(
                    prototype, self.symbol_iterator.unwrap(), method.clone(), Some((true, true, true)),
                )?;
            }
            self.store_property(prototype, name.into(), method, Some((true, true, true)))?;
        }
        let next = self.native_function(Builtin::FormData(Op::Next), "next")?;
        self.store_property(iterator_prototype, "next".into(), next, Some((true, true, true)))?;
        for (object, tag) in [(prototype, "FormData"), (iterator_prototype, "FormData Iterator")] {
            self.store_symbol_property(
                object,
                self.symbol_to_string_tag.unwrap(),
                Value::String(tag.into()),
                Some((false, false, true)),
            )?;
        }
        Ok(())
    }

    fn form_data_room(&self, added: usize) -> Result<usize, Fault> {
        self.value_bytes.checked_add(added)
            .filter(|total| *total <= self.limits.heap.retained_values)
            .ok_or_else(|| Fault::new("FormData retained storage allowance exhausted."))
    }

    pub(super) fn form_data_id(&self, value: &Value, iterator: bool) -> Result<usize, Fault> {
        if let Value::Object(id) = value {
            let state = self.object(*id)?.form_data.as_deref().map(|data| &data.0);
            if matches!((state, iterator), (Some(State::Entries(_)), false) | (Some(State::Iterator { .. }), true)) {
                return Ok(*id);
            }
        }
        Err(invalid("FormData operation has an incompatible receiver."))
    }

    fn form_data_entries(&self, id: usize) -> &Vec<Entry> {
        match &self.objects[id].form_data.as_deref().unwrap().0 {
            State::Entries(entries) => entries,
            State::Iterator { .. } => unreachable!(),
        }
    }

    fn form_data_entries_mut(&mut self, id: usize) -> &mut Vec<Entry> {
        match &mut self.objects[id].form_data.as_deref_mut().unwrap().0 {
            State::Entries(entries) => entries,
            State::Iterator { .. } => unreachable!(),
        }
    }

    fn publish_form_data(&mut self, state: State, prototype: Option<Ordinary>) -> Result<Value, Fault> {
        let retained = self.form_data_room(std::mem::size_of::<Data>())?;
        let id = self.new_object(None)?;
        self.objects[id].prototype = prototype;
        self.objects[id].form_data = Some(Box::new(Data(state)));
        self.value_bytes = retained;
        Ok(Value::Object(id))
    }

    // The URL parser takes bytes, preserves duplicates and does not interpret
    // an initial question mark or a UTF-8 BOM as framing.
    pub(super) fn form_data_from_urlencoded(&mut self, input: &[u8]) -> Result<Value, Fault> {
        self.prepare_fetch_values(|runtime| {
            runtime.work(input.len())?;
            let mut entries = Vec::new();
            let mut start = 0;
            let mut equals = None;
            for (batch, bytes) in input.chunks(FORM_PARSE_BATCH).enumerate() {
                runtime.check_execution_time()?;
                let base = batch * FORM_PARSE_BATCH;
                for (offset, &byte) in bytes.iter().enumerate() {
                    let at = base + offset;
                    if byte == b'&' {
                        if start < at {
                            runtime.push_form_urlencoded_entry(&mut entries, &input[start..at], equals)?;
                        }
                        start = at + 1;
                        equals = None;
                    } else if byte == b'=' && equals.is_none() {
                        equals = Some(at - start);
                    }
                }
            }
            if start < input.len() {
                runtime.push_form_urlencoded_entry(&mut entries, &input[start..], equals)?;
            }
            let prototype = runtime.form_data_roots.prototype.map(Ordinary::Object);
            runtime.publish_form_data(State::Entries(entries), prototype)
        })
    }

    fn push_form_urlencoded_entry(
        &mut self, entries: &mut Vec<Entry>, field: &[u8], equals: Option<usize>,
    ) -> Result<(), Fault> {
        self.step()?;
        self.reserve_form_data_entry(entries)?;
        let (name, value) = match equals {
            Some(at) => (&field[..at], &field[at + 1..]),
            None => (field, &[][..]),
        };
        let name = self.form_urlencoded_component(name)?;
        let value = self.form_urlencoded_component(value)?;
        entries.push(Entry { name, value: EntryValue::Text(value) });
        Ok(())
    }

    fn reserve_form_data_entry(&mut self, entries: &mut Vec<Entry>) -> Result<(), Fault> {
        if entries.len() == entries.capacity() {
            let old = entries.capacity();
            let target = old.checked_add(old.max(1)).ok_or_else(overflow)?;
            let slot = std::mem::size_of::<Entry>();
            self.form_data_room(target.checked_mul(slot).ok_or_else(overflow)?)?;
            entries.try_reserve_exact(target - old)
                .map_err(|_| Fault::new("Could not reserve form entries."))?;
            let growth = (entries.capacity() - old).checked_mul(slot).ok_or_else(overflow)?;
            self.value_bytes = self.form_data_room(growth)?;
        }
        Ok(())
    }

    fn form_urlencoded_component(&mut self, input: &[u8]) -> Result<String, Fault> {
        self.work(input.len())?;
        self.form_data_room(input.len())?;
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(input.len())
            .map_err(|_| Fault::new("Could not reserve URL-encoded form bytes."))?;
        super::url_api::percent_decode_bytes(input, true, &mut bytes, FORM_PARSE_BATCH, || {
            self.check_execution_time()
        })?;
        let decoded = self.headers_hold(bytes.capacity(), |runtime| runtime.decode_form_utf8(&bytes))?;
        self.value_bytes = self.form_data_room(decoded.capacity())?;
        Ok(decoded)
    }

    pub(super) fn form_data_construct(
        &mut self, args: &[Value], new_target: Option<usize>, host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        self.check_native_call_stack("FormData constructor")?;
        self.call_depth += 1;
        let marker = self.inhibit_transient_collection();
        let result = self.construct_native_form_data(args, new_target, host);
        self.restore_transient_marker(marker);
        self.call_depth -= 1;
        result
    }

    fn construct_native_form_data(
        &mut self, args: &[Value], new_target: Option<usize>, host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let caller = self.native_access_caller.unwrap_or_else(|| self.browser_global.map(|(window, _)| window));
        host.native_operation_caller(caller);
        let form = match args.first() {
            None | Some(Value::Undefined) => None,
            Some(Value::Host(form)) => {
                if let Err((kind, message)) = host.form_data_form(*form) {
                    return Err(self.form_data_constructor_error(kind, &message)?);
                }
                Some(*form)
            }
            _ => return Err(invalid("FormData requires a genuine HTMLFormElement.")),
        };
        let submitter = args.get(1).filter(|value| !matches!(value, Value::Undefined | Value::Null));
        if let Some(submitter) = submitter {
            if let Err((kind, message)) = host.form_data_submitter(submitter) {
                return Err(self.form_data_constructor_error(kind, &message)?);
            }
        }
        let prototype = self.form_data_constructor_prototype(new_target, host)?;
        let Some(form) = form else {
            return self.publish_form_data(State::Entries(Vec::new()), prototype);
        };
        self.with_native_form_data(form, submitter, caller, host, EntryListUse::Constructor, |runtime, source, observed, _| {
            if observed {
                runtime.copy_form_data_list(source, prototype)
            } else {
                // The tracked dispatch reclaimed the event, so its unescaped
                // list can become the constructor result.
                runtime.objects[source].prototype = prototype;
                Ok(Value::Object(source))
            }
        })
    }

    fn with_native_form_data<T>(
        &mut self, form: u32, submitter: Option<&Value>, caller: Option<u32>, host: &mut dyn Host,
        usage: EntryListUse, consume: impl FnOnce(&mut Self, usize, bool, &mut dyn Host) -> Result<T, Fault>,
    ) -> Result<T, Fault> {
        // The selected native form backend belongs to the main document.
        let event_prototype = self.with_intrinsic_realm(None, |runtime| {
            runtime.ensure_global_intrinsics("FormData")?;
            Ok(runtime.form_data_roots.prototype.map(Ordinary::Object))
        })?;
        host.native_operation_caller(caller);
        let mut native_failure = None;
        let staged = self.stage_native_values(|runtime, retain| {
            let mut entries = Vec::new();
            let mut stopped = None;
            let collection = host.collect_form_data(form, submitter, &mut |name, value| {
                match runtime.copy_form_control_entry(&mut entries, name, value) {
                    Ok(()) => Ok(()),
                    Err(fault) => {
                        stopped = Some(fault);
                        Err("Form data entry collection stopped.".into())
                    }
                }
            });
            if let Some(fault) = stopped {
                return Err(fault);
            }
            if let Err(error) = collection {
                native_failure = Some(error);
                return Err(Fault::new("Native form data collection refused."));
            }
            let payload = runtime.publish_form_data(State::Entries(entries), event_prototype)?;
            let Value::Object(source) = payload else { unreachable!() };
            host.prepare_event_dispatch().map_err(Fault::new)?;
            let token = host.begin_form_data_event(form, source).map_err(Fault::new)?;
            let mut observed = false;
            let result = runtime.dispatch_event_callbacks_in_job(
                token, host, None, Some((Some(&payload), &mut observed)), matches!(usage, EntryListUse::UserSubmit),
            );
            *retain = observed;
            result?;
            host.native_operation_caller(caller);
            let output = consume(runtime, source, observed, host)?;
            *retain |= matches!(usage, EntryListUse::Constructor);
            Ok(output)
        });

        if let Some((kind, message)) = native_failure {
            return Err(self.form_data_constructor_error(kind, &message)?);
        }
        staged
    }

    pub(super) fn submit_native_form_data(
        &mut self, form: u32, submitter: Option<u32>, caller: Option<u32>, host: &mut dyn Host,
    ) -> Result<(), Fault> {
        host.native_operation_caller(caller);
        if !host.script_form_submission_available(form).map_err(Fault::new)? {
            return Ok(());
        }
        self.check_native_call_stack("Form submission entry list")?;
        self.call_depth += 1;
        let marker = self.inhibit_transient_collection();
        let submitter_value = submitter.map(Value::Host);
        let result = self.with_native_form_data(
            form, submitter_value.as_ref(), caller, host, EntryListUse::ScriptSubmit,
            |runtime, list, _, host| {
                let Some((target, current)) = host.script_form_submission_target(form, submitter).map_err(Fault::new)?
                else { return Ok(()); };
                let limit = target.encoded_limit();
                let submission = runtime.encode_form_navigation(list, target, &current, host, limit)?
                    .map_err(Fault::new)?;
                runtime.check_execution_time()?;
                host.queue_script_form_navigation(submission, &current).map_err(Fault::new)
            },
        );
        self.restore_transient_marker(marker);
        self.call_depth -= 1;
        result
    }

    pub(crate) fn invoke_user_form_submission(
        &mut self, form: u32, submitter: Option<u32>, window: u32, host: &mut dyn Host,
        current: &crate::navigation::Location, base: &crate::navigation::Location,
    ) -> Result<Option<crate::forms::Submission>, String> {
        self.flush_native_microtask_cancellations(host);
        let mut submission = Ok(None);
        // This native entry has no author stack. Keep the staging marker live
        // but leave the depths clear so listener microtasks can checkpoint.
        let marker = self.inhibit_transient_collection();
        let submitter_value = submitter.map(Value::Host);
        let result = self.with_native_form_data(
            form, submitter_value.as_ref(), Some(window), host, EntryListUse::UserSubmit,
            |runtime, list, _, host| {
                // Read the current action and encoding after event listeners and
                // their checkpoints, while the final entry list is still live.
                match host.user_form_submission_target(form, submitter, current, base) {
                    Ok(Some(target)) => {
                        // Leave the smaller GET URL limit to the native target
                        // so exceeding it remains a host submission refusal.
                        submission = runtime.encode_form_navigation(
                            list, target, current, host, crate::http::MAX_FORM_BYTES,
                        )?.map(Some);
                    }
                    Ok(None) => {}
                    Err(error) => submission = Err(error),
                }
                Ok(Value::Undefined)
            },
        );
        self.restore_transient_marker(marker);
        self.finish_invocation(result, host)?;
        submission
    }

    fn encode_form_navigation(
        &mut self, list: usize, target: crate::forms::SubmissionTarget,
        current: &crate::navigation::Location, host: &mut dyn Host, text_limit: usize,
    ) -> Result<Result<crate::forms::Submission, String>, Fault> {
        // A native host can refuse a target without turning that refusal
        // into a fatal JavaScript job failure.
        let submission = if let Some(encoding) = target.text_encoding() {
            let encoded = self.encode_form_submission(list, encoding, text_limit)?;
            target.finish_text(encoded, current)
        } else {
            let (body, boundary) = self.snapshot_multipart_form_navigation(list, host)?;
            target.finish_multipart(body, boundary, current)
        };
        Ok(submission)
    }

    fn encode_form_submission(
        &mut self, list: usize, encoding: crate::forms::TextFormEncoding, limit: usize,
    ) -> Result<String, Fault> {
        let limit = limit.min(self.limits.heap.retained_values.saturating_sub(self.value_bytes));
        let mut size = 0usize;
        self.visit_form_submission_chars(list, limit, encoding, |ch| {
            size = size.checked_add(ch.len_utf8()).filter(|size| *size <= limit)
                .ok_or("Encoded form values exceed this browser's request limit.")?;
            Ok(())
        })?;
        // The entry list cannot change between these two native passes. An
        // exact allocation avoids relocating the encoded prefix or holding
        // the old and replacement buffers at the same time.
        let mut encoded = String::new();
        encoded.try_reserve_exact(size)
            .map_err(|_| Fault::new("Cannot reserve encoded form values."))?;
        self.form_data_room(encoded.capacity())?;
        self.visit_form_submission_chars(list, size, encoding, |ch| {
            if ch.len_utf8() > size - encoded.len() {
                return Err("Encoded form size changed while writing.".into());
            }
            encoded.push(ch);
            Ok(())
        })?;
        Ok(encoded)
    }

    fn visit_form_submission_chars(
        &mut self, list: usize, limit: usize, encoding: crate::forms::TextFormEncoding,
        mut write: impl FnMut(char) -> Result<(), String>,
    ) -> Result<(), Fault> {
        self.check_execution_time()?;
        for index in 0..self.form_data_entries(list).len() {
            self.step()?;
            let entry = &self.form_data_entries(list)[index];
            let value_len = self.form_submission_value(entry)?.len();
            self.work(entry.name.len().saturating_add(value_len).min(limit.saturating_add(1)))?;
            let entry = &self.form_data_entries(list)[index];
            let value = self.form_submission_value(entry)?;
            let result = crate::forms::visit_submission_entry(encoding, &entry.name, value.chars(), index != 0, || {
                if self.execution_interrupt.as_ref().is_some_and(|stop| stop.is_cancelled()) {
                    return Err("Script execution cancelled.".into());
                }
                if std::time::Instant::now() >= self.job_deadline {
                    return Err("Form submission ran out of execution time.".into());
                }
                Ok(())
            }, &mut write);
            self.check_execution_time()?;
            result.map_err(Fault::new)?;
        }
        Ok(())
    }

    fn form_submission_value<'a>(&'a self, entry: &'a Entry) -> Result<&'a str, Fault> {
        match &entry.value {
            EntryValue::Text(text) => Ok(text),
            EntryValue::File(id) => self.object(*id)?.blob.as_deref().and_then(|file| file.file_name())
                .ok_or_else(|| Fault::new("Form submission File entry is unavailable.")),
        }
    }

    fn form_data_constructor_error(&mut self, kind: &'static str, message: &str) -> Result<Fault, Fault> {
        Ok(match kind {
            "TypeError" => invalid(message),
            "Error" => Fault::new(message),
            _ => Fault::thrown(self.native_dom_exception(kind, message)?),
        })
    }

    fn copy_form_control_entry(
        &mut self, entries: &mut Vec<Entry>, name: &str, value: crate::forms::FormEntryValue<'_>,
    ) -> Result<(), Fault> {
        self.reserve_form_data_entry(entries)?;
        self.work(name.len())?;
        let name = self.copy_form_entry_string(name)?;
        let bytes = value.with_chars(|chars| {
            let mut bytes = 0usize;
            for (i, scalar) in chars.enumerate() {
                if i % FORM_PARSE_BATCH == 0 {
                    self.check_execution_time()?;
                }
                bytes = bytes.checked_add(scalar.len_utf8()).ok_or_else(overflow)?;
            }
            Ok::<usize, Fault>(bytes)
        })?;
        self.work(bytes.saturating_mul(2))?;
        self.form_data_room(bytes)?;
        let mut text = String::new();
        text.try_reserve_exact(bytes).map_err(|_| overflow())?;
        value.with_chars(|chars| {
            for (i, scalar) in chars.enumerate() {
                if i % FORM_PARSE_BATCH == 0 {
                    self.check_execution_time()?;
                }
                text.push(scalar);
            }
            Ok::<(), Fault>(())
        })?;
        self.value_bytes = self.form_data_room(text.capacity())?;
        entries.push(Entry { name, value: EntryValue::Text(text) });
        Ok(())
    }

    fn reserve_form_entry_string(&mut self, bytes: usize) -> Result<String, Fault> {
        self.form_data_room(bytes)?;
        let mut text = String::new();
        text.try_reserve_exact(bytes).map_err(|_| overflow())?;
        self.value_bytes = self.form_data_room(text.capacity())?;
        Ok(text)
    }

    fn copy_form_entry_string(&mut self, input: &str) -> Result<String, Fault> {
        let mut text = self.reserve_form_entry_string(input.len())?;
        let mut offset = 0;
        while offset < input.len() {
            self.check_execution_time()?;
            let end = input.floor_char_boundary(offset.saturating_add(FORM_PARSE_BATCH));
            text.push_str(&input[offset..end]);
            offset = end;
        }
        Ok(text)
    }

    fn copy_retained_form_entry_string(
        &mut self, source: usize, index: usize, field: fn(&Entry) -> &str,
    ) -> Result<String, Fault> {
        let bytes = field(&self.form_data_entries(source)[index]).len();
        self.work(bytes)?;
        let mut text = self.reserve_form_entry_string(bytes)?;
        let mut offset = 0;
        while offset < bytes {
            self.check_execution_time()?;
            let input = field(&self.form_data_entries(source)[index]);
            let end = input.floor_char_boundary(offset.saturating_add(FORM_PARSE_BATCH));
            text.push_str(&input[offset..end]);
            offset = end;
        }
        Ok(text)
    }

    fn copy_form_data_list(&mut self, source: usize, prototype: Option<Ordinary>) -> Result<Value, Fault> {
        self.prepare_fetch_values(|runtime| {
            let mut entries = Vec::new();
            for index in 0..runtime.form_data_entries(source).len() {
                runtime.step()?;
                runtime.reserve_form_data_entry(&mut entries)?;
                let name = runtime.copy_retained_form_entry_string(source, index, |entry| &entry.name)?;
                let value = match &runtime.form_data_entries(source)[index].value {
                    EntryValue::Text(_) => EntryValue::Text(runtime.copy_retained_form_entry_string(source, index, |entry| {
                        let EntryValue::Text(text) = &entry.value else { unreachable!() };
                        text
                    })?),
                    EntryValue::File(id) => EntryValue::File(*id),
                };
                entries.push(Entry { name, value });
            }
            runtime.publish_form_data(State::Entries(entries), prototype)
        })
    }

    fn form_data_constructor_prototype(
        &mut self, new_target: Option<usize>, host: &mut dyn Host,
    ) -> Result<Option<Ordinary>, Fault> {
        let prototype = if let Some(target) = new_target {
            let value = self.get_ordinary_property_with_host(Ordinary::Function(target), "prototype", host)?;
            if matches!(value, Value::Host(_)) {
                return Err(Fault::new("Native host object class prototypes are not implemented."));
            }
            if let Some(prototype) = Ordinary::from_value(&value) {
                Some(prototype)
            } else {
                let mut constructor = target;
                while let Some(Function::Bound(bound)) = self.functions.get(constructor) {
                    let target = bound.target;
                    self.step()?;
                    constructor = target;
                }
                self.with_intrinsic_realm(self.function_realms[constructor], |runtime| {
                    runtime.ensure_global_intrinsics("FormData")?;
                    Ok(runtime.form_data_roots.prototype.map(Ordinary::Object))
                })?
            }
        } else {
            self.form_data_roots.prototype.map(Ordinary::Object)
        };
        Ok(prototype)
    }
}


enum EntryInput {
    Text(String),
    Blob { source: usize, filename: Option<String> },
}

impl Runtime {
    fn form_data_string(&mut self, value: &Value, host: &mut dyn Host) -> Result<String, Fault> {
        let value = self.copy_value(value)?;
        self.blob_string(value, host)
    }

    fn form_data_input(&mut self, args: &[Value], host: &mut dyn Host) -> Result<EntryInput, Fault> {
        if let Value::Object(source) = args[1] {
            if self.object(source)?.blob.is_some() {
                let filename = args.get(2).filter(|value| !matches!(value, Value::Undefined));
                let filename = filename.map(|value| self.form_data_string(value, host)).transpose()?;
                return Ok(EntryInput::Blob { source, filename });
            }
        }
        if args.len() > 2 {
            return Err(invalid("Providing a filename requires a genuine Blob."));
        }
        self.form_data_string(&args[1], host).map(EntryInput::Text)
    }

    fn form_data_lookup(&mut self, id: usize, name: &str) -> Result<(Option<usize>, usize, usize), Fault> {
        let mut first = None;
        let mut matches = 0usize;
        let mut released = 0usize;
        for index in 0..self.form_data_entries(id).len() {
            let length = self.form_data_entries(id)[index].name.len().min(name.len());
            self.work(length.checked_add(1).ok_or_else(overflow)?)?;
            let entry = &self.form_data_entries(id)[index];
            if entry.name == name {
                first.get_or_insert(index);
                matches += 1;
                released = released.checked_add(entry.text_storage()).ok_or_else(overflow)?;
            }
        }
        Ok((first, matches, released))
    }

    fn form_data_grow(
        &mut self, id: usize, appending: bool, scratch: usize,
    ) -> Result<Option<Vec<Entry>>, Fault> {
        let entries = self.form_data_entries(id);
        if !appending || entries.len() < entries.capacity() {
            return Ok(None);
        }
        let capacity = entries.len().checked_add(entries.len().max(1)).ok_or_else(overflow)?;
        self.work(entries.len())?;
        let size = capacity.checked_mul(std::mem::size_of::<Entry>()).ok_or_else(overflow)?;
        self.form_data_room(size.checked_add(scratch).ok_or_else(overflow)?)?;
        let mut replacement = Vec::new();
        replacement.try_reserve_exact(capacity).map_err(|_| Fault::new("Could not reserve FormData entries."))?;
        let size = replacement.capacity().checked_mul(std::mem::size_of::<Entry>()).ok_or_else(overflow)?;
        self.form_data_room(size.checked_add(scratch).ok_or_else(overflow)?)?;
        Ok(Some(replacement))
    }

    fn put_form_data_entry(
        &mut self, id: usize, replace: bool, name: String, input: EntryInput, host: &mut dyn Host,
    ) -> Result<(), Fault> {
        let (first, _, released) = if replace { self.form_data_lookup(id, &name)? } else { (None, 0, 0) };
        let input_storage = match &input {
            EntryInput::Text(text) => text.capacity(),
            EntryInput::Blob { filename, .. } => filename.as_ref().map_or(0, String::capacity),
        };
        let scratch = name.capacity().checked_add(input_storage).ok_or_else(overflow)?;
        let mut growth = self.form_data_grow(id, first.is_none(), scratch)?;
        let temporary_slots = growth.as_ref().map_or(0, Vec::capacity)
            .checked_mul(std::mem::size_of::<Entry>()).ok_or_else(overflow)?;
        let previous_slots = if growth.is_some() {
            self.form_data_entries(id).capacity().checked_mul(std::mem::size_of::<Entry>()).ok_or_else(overflow)?
        } else {
            0
        };
        let scratch = temporary_slots.checked_add(scratch).ok_or_else(overflow)?;
        self.form_data_room(scratch)?;
        let released = released.checked_add(previous_slots).ok_or_else(overflow)?;
        let storage = match &input {
            EntryInput::Text(text) => name.capacity().checked_add(text.capacity()).ok_or_else(overflow)?,
            EntryInput::Blob { .. } => name.capacity(),
        };
        let added = temporary_slots.checked_add(storage).ok_or_else(overflow)?;
        self.value_bytes.checked_sub(released).ok_or_else(overflow)?;
        let value = match input {
            EntryInput::Text(text) => EntryValue::Text(text),
            EntryInput::Blob { source, filename } => {
                let held = temporary_slots.checked_add(name.capacity()).ok_or_else(overflow)?;
                let file = self.headers_hold(held, |runtime| runtime.file_for_form_data(source, filename, host))?;
                EntryValue::File(file)
            }
        };
        // All allocation and conversions have finished. The retained entry charge
        // fits the checked scratch allowance and the old entries release once.
        let retained = self.value_bytes - released + added;
        let entries = self.form_data_entries_mut(id);
        if let Some(mut replacement) = growth.take() {
            replacement.append(entries);
            *entries = replacement;
        }
        let entry = Entry { name, value };
        if let Some(first) = first {
            let mut index = 0usize;
            entries.retain(|existing| {
                let keep = index <= first || existing.name != entry.name;
                index += 1;
                keep
            });
            entries[first] = entry;
        } else {
            entries.push(entry);
        }
        self.value_bytes = retained;
        Ok(())
    }

    fn form_data_entry_text(&self, id: usize, index: usize, key: bool) -> &str {
        let entry = &self.form_data_entries(id)[index];
        if key {
            &entry.name
        } else if let EntryValue::Text(text) = &entry.value {
            text
        } else {
            unreachable!()
        }
    }

    fn form_data_copy_entry_text(&mut self, id: usize, index: usize, key: bool) -> Result<String, Fault> {
        let length = self.form_data_entry_text(id, index, key).len();
        self.work(length)?;
        self.form_data_room(length)?;
        let mut output = String::new();
        output.try_reserve_exact(length).map_err(|_| Fault::new("Could not copy FormData text."))?;
        self.form_data_room(output.capacity())?;
        output.push_str(self.form_data_entry_text(id, index, key));
        Ok(output)
    }

    fn form_data_value_at(&mut self, id: usize, index: usize) -> Result<Value, Fault> {
        match self.form_data_entries(id)[index].value {
            EntryValue::Text(_) => self.form_data_copy_entry_text(id, index, false).map(Value::String),
            EntryValue::File(file) => Ok(Value::Object(file)),
        }
    }

    fn form_data_pair_at(&mut self, id: usize, index: usize) -> Result<(Value, Value), Fault> {
        let name = self.form_data_copy_entry_text(id, index, true)?;
        let value = self.headers_hold(name.capacity(), |runtime| runtime.form_data_value_at(id, index))?;
        Ok((Value::String(name), value))
    }

    fn form_data_read(&mut self, op: Op, id: usize, name: &str) -> Result<Value, Fault> {
        let (first, count, released) = self.form_data_lookup(id, name)?;
        match op {
            Op::Delete => {
                let retained = self.value_bytes.checked_sub(released).ok_or_else(overflow)?;
                self.form_data_entries_mut(id).retain(|entry| entry.name != name);
                self.value_bytes = retained;
                Ok(Value::Undefined)
            }
            Op::Has => Ok(Value::Bool(first.is_some())),
            Op::Get => first.map_or(Ok(Value::Null), |index| self.form_data_value_at(id, index)),
            Op::GetAll => self.prepare_fetch_values(|runtime| {
                let array = runtime.new_object(Some(count))?;
                let end = runtime.form_data_entries(id).len();
                let mut output_index = 0;
                for index in first.unwrap_or(end)..end {
                    if runtime.form_data_entries(id)[index].name == name {
                        let value = runtime.form_data_value_at(id, index)?;
                        runtime.set_property(array, output_index.to_string(), value)?;
                        output_index += 1;
                    }
                }
                Ok(Value::Object(array))
            }),
            _ => unreachable!(),
        }
    }
}


impl Runtime {
    fn form_data_iteration_result(&mut self, value: Value, done: bool) -> Result<Value, Fault> {
        let result = self.new_object(None)?;
        self.set_property(result, "value".into(), value)?;
        self.set_property(result, "done".into(), Value::Bool(done))?;
        Ok(Value::Object(result))
    }

    fn form_data_next(&mut self, iterator: usize) -> Result<Value, Fault> {
        let State::Iterator { source, index, kind } = self.objects[iterator].form_data.as_deref().unwrap().0
            else { unreachable!() };
        self.step()?;
        if index >= self.form_data_entries(source).len() {
            // Web IDL keeps the index live, even after reporting exhaustion.
            return self.prepare_fetch_values(|runtime| {
                runtime.form_data_iteration_result(Value::Undefined, true)
            });
        }
        let result = self.prepare_fetch_values(|runtime| {
            let value = match kind {
                Iteration::Keys => Value::String(runtime.form_data_copy_entry_text(source, index, true)?),
                Iteration::Values => runtime.form_data_value_at(source, index)?,
                Iteration::Entries => {
                    let (name, value) = runtime.form_data_pair_at(source, index)?;
                    let array = runtime.new_object(Some(2))?;
                    runtime.set_property(array, "0".into(), name)?;
                    runtime.set_property(array, "1".into(), value)?;
                    Value::Object(array)
                }
            };
            runtime.form_data_iteration_result(value, false)
        })?;
        let State::Iterator { index: next, .. } = &mut self.objects[iterator].form_data.as_deref_mut().unwrap().0
            else { unreachable!() };
        *next = index + 1;
        Ok(result)
    }

    fn form_data_for_each(&mut self, id: usize, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        let Some(Value::Function(callback)) = args.first() else {
            return Err(invalid("FormData forEach callback must be callable."));
        };
        let receiver = args.get(1).unwrap_or(&Value::Undefined);
        let mut index = 0;
        while index < self.form_data_entries(id).len() {
            self.step()?;
            let (name, value) = self.form_data_pair_at(id, index)?;
            let receiver = self.copy_value(receiver)?;
            self.call_value(Value::Function(*callback), &[value, name, Value::Object(id)], receiver, host)?;
            index += 1;
        }
        Ok(Value::Undefined)
    }

    pub(super) fn form_data_builtin(
        &mut self, op: Op, args: &[Value], this: Value, host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        if matches!(op, Op::Constructor) {
            return Err(invalid("FormData requires new."));
        }
        if matches!(op, Op::Next) {
            let iterator = self.form_data_id(&this, true)?;
            return self.form_data_next(iterator);
        }
        let id = self.form_data_id(&this, false)?;
        match op {
            Op::Keys | Op::Values | Op::Entries => {
                let kind = match op {
                    Op::Keys => Iteration::Keys,
                    Op::Values => Iteration::Values,
                    _ => Iteration::Entries,
                };
                let state = State::Iterator { source: id, index: 0, kind };
                let prototype = self.form_data_roots.iterator_prototype.map(Ordinary::Object);
                return self.publish_form_data(state, prototype);
            }
            Op::ForEach => return self.form_data_for_each(id, args, host),
            _ => {}
        }
        if args.len() < op.arity() {
            return Err(invalid("Missing required FormData argument."));
        }
        let name = self.form_data_string(&args[0], host)?;
        if matches!(op, Op::Append | Op::Set) {
            let input = self.headers_hold(name.capacity(), |runtime| runtime.form_data_input(args, host))?;
            self.put_form_data_entry(id, matches!(op, Op::Set), name, input, host)?;
            Ok(Value::Undefined)
        } else {
            self.headers_hold(name.capacity(), |runtime| runtime.form_data_read(op, id, &name))
        }
    }
}

#[cfg(test)]
#[path = "form_data_api_tests.rs"]
mod tests;

#[cfg(test)]
mod document_entry_storage_tests {
    use super::*;

    #[derive(Default)]
    struct FormHost {
        refuse_begin: bool,
        refuse_delivery: bool,
        finished: usize,
    }

    impl Host for FormHost {
        fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { unreachable!() }
        fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { unreachable!() }
        fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { unreachable!() }

        fn form_data_form(&self, _: u32) -> Result<(), (&'static str, String)> { Ok(()) }

        fn collect_form_data(
            &mut self, _: u32, _: Option<&Value>, entry: &mut crate::forms::FormEntryVisitor<'_>,
        ) -> Result<(), (&'static str, String)> {
            entry("name", crate::forms::FormEntryValue::Text("value")).map_err(|message| ("Error", message))
        }

        fn prepare_event_dispatch(&mut self) -> Result<(), String> { Ok(()) }

        fn begin_form_data_event(&mut self, _: u32, _: usize) -> Result<usize, String> {
            if self.refuse_begin { return Err("Fixture refused event admission.".into()); }
            Ok(0)
        }

        fn next_event_callback(&mut self, _: usize) -> Result<Option<super::super::EventCallback>, String> {
            if self.refuse_delivery { return Err("Fixture refused event delivery.".into()); }
            Ok(None)
        }

        fn finish_payload_dispatch(&mut self, _: usize, observed: bool) -> Result<bool, String> {
            assert!(!observed);
            self.finished += 1;
            Ok(true)
        }
    }

    #[test]
    fn form_data_document_releases_unpublished_payload_and_keeps_one_unobserved_result() {
        let mut runtime = Runtime::for_test();
        runtime.ensure_global_intrinsics("FormData").unwrap();
        let original_objects = runtime.objects.len();
        let original_bytes = runtime.value_bytes;
        let mut host = FormHost { refuse_begin: true, ..FormHost::default() };
        let args = [Value::Host(42)];

        assert!(runtime.form_data_construct(&args, None, &mut host).is_err());
        assert_eq!((runtime.objects.len(), runtime.value_bytes), (original_objects, original_bytes));
        assert_eq!(host.finished, 0);

        host.refuse_begin = false;
        host.refuse_delivery = true;
        assert!(runtime.form_data_construct(&args, None, &mut host).is_err());
        assert_eq!((runtime.objects.len(), runtime.value_bytes), (original_objects, original_bytes));
        assert_eq!(host.finished, 1);

        host.refuse_delivery = false;
        let result = runtime.form_data_construct(&args, None, &mut host).unwrap();
        let list = runtime.form_data_entries(runtime.form_data_id(&result, false).unwrap());
        assert_eq!(list.len(), 1);
        let retained = list.capacity() * std::mem::size_of::<Entry>()
            + list[0].text_storage() + std::mem::size_of::<Data>();
        assert_eq!((runtime.objects.len(), runtime.value_bytes), (original_objects + 1, original_bytes + retained));
        assert_eq!(host.finished, 2);
    }
}
