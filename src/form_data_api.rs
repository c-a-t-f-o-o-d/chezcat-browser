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
        if args.first().is_some_and(|value| !matches!(value, Value::Undefined))
            || args.get(1).is_some_and(|value| !matches!(value, Value::Undefined | Value::Null))
        {
            return Err(invalid("Constructing FormData with a form or submitter is unavailable."));
        }
        self.check_native_call_stack("FormData constructor")?;
        self.call_depth += 1;
        let result = self.construct_empty_form_data(new_target, host);
        self.call_depth -= 1;
        result
    }

    fn construct_empty_form_data(&mut self, new_target: Option<usize>, host: &mut dyn Host) -> Result<Value, Fault> {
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
        self.publish_form_data(State::Entries(Vec::new()), prototype)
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
