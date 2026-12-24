//! RegExp consumes and returns the VM's actual UTF-16 string values. The
//! matcher, captures and lastIndex share the existing code-unit engine.
use super::*;

#[derive(Clone)]
enum FormatUnits<'a> {
    Scalar(std::str::EncodeUtf16<'a>),
    Raw(std::iter::Copied<std::slice::Iter<'a, u16>>),
}
impl<'a> FormatUnits<'a> {
    fn of(value: &'a Value) -> Self {
        match value {
            Value::String(text) => Self::Scalar(text.encode_utf16()),
            Value::StringUnits(units) => Self::Raw(units.iter().copied()),
            _ => unreachable!("converted RegExp formatting string"),
        }
    }
}
impl Iterator for FormatUnits<'_> {
    type Item = u16;
    fn next(&mut self) -> Option<u16> {
        match self { Self::Scalar(iter) => iter.next(), Self::Raw(iter) => iter.next() }
    }
}

impl Runtime {
    // ECMA-262 RegExpHasFlag and get RegExp.prototype.source use internal
    // state, never public properties or author conversion hooks.
    pub(super) fn regexp_metadata(&mut self, name: &str, receiver: Value) -> Result<Value, Fault> {
        let Value::Object(id) = receiver else {
            return Err(Fault::exception("TypeError", "RegExp metadata requires a RegExp receiver."));
        };
        let Some(expression) = self.object(id)?.regexp.clone() else {
            if Some(id) == self.regexp_prototype {
                return if name == "source" { self.checked_value(Value::String("(?:)".into())) }
                    else { Ok(Value::Undefined) };
            }
            return Err(Fault::exception("TypeError", "RegExp metadata requires a RegExp receiver."));
        };
        let value = match name {
            "source" => return self.regexp_source_value(&expression),
            "global" => expression.flags.global,
            "ignoreCase" => expression.flags.insensitive,
            "multiline" => expression.flags.multiline,
            "dotAll" => expression.flags.dot_all,
            "sticky" => expression.flags.sticky,
            "unicode" => expression.flags.unicode && !expression.flags.unicode_sets,
            "unicodeSets" => expression.flags.unicode_sets,
            "hasIndices" => expression.flags.has_indices,
            _ => return Err(Fault::new("Invalid RegExp metadata getter.")),
        };
        Ok(Value::Bool(value))
    }

    // https://262.ecma-international.org/17.0/#sec-get-regexp.prototype.flags
    pub(super) fn regexp_flags(&mut self, receiver: Value, host: &mut dyn Host) -> Result<Value, Fault> {
        if !matches!(receiver, Value::Object(_) | Value::Function(_) | Value::Host(_)) {
            return Err(Fault::exception("TypeError", "RegExp flags requires an object receiver."));
        }
        self.reject_foreign_window(&receiver, host)?;
        let marker = self.inhibit_transient_collection();
        let result = (|| {
            let mut flags = String::new();
            flags.try_reserve_exact(8).map_err(|_| Fault::new("RegExp flags allocation failed."))?;
            for (index, (name, flag)) in [("hasIndices", 'd'), ("global", 'g'), ("ignoreCase", 'i'),
                ("multiline", 'm'), ("dotAll", 's'), ("unicode", 'u'), ("unicodeSets", 'v'), ("sticky", 'y')].into_iter().enumerate() {
                // A preceding ordinary Window getter can revoke access even
                // when the next Get stays entirely inside the VM.
                if index != 0 { self.reject_foreign_window(&receiver, host)?; }
                if self.read_property(&receiver, name, host)?.truthy() { flags.push(flag); }
            }
            self.checked_value(Value::String(flags))
        })();
        self.restore_transient_marker(marker);
        result
    }

    // https://262.ecma-international.org/17.0/#sec-regexp.prototype.tostring
    pub(super) fn regexp_to_string(&mut self, receiver: Value, host: &mut dyn Host) -> Result<Value, Fault> {
        if !matches!(receiver, Value::Object(_) | Value::Function(_) | Value::Host(_)) {
            return Err(Fault::exception("TypeError", "RegExp.prototype.toString requires an object receiver."));
        }
        self.reject_foreign_window(&receiver, host)?;
        let marker = self.inhibit_transient_collection();
        let mut owned = 0usize;
        let result = (|| {
            let source = self.read_property(&receiver, "source", host)?;
            let source = self.primitive_with_hint(source, true, host)?;
            let source = self.regexp_capture_primitive(source, &mut owned)?;
            // Source coercion must finish before flags Get: either can run
            // author code, throw, or change the later observable property.
            // Ordinary current-Window accessors also need revalidation after
            // the source getter/conversion has had a chance to revoke access.
            self.reject_foreign_window(&receiver, host)?;
            let flags = self.read_property(&receiver, "flags", host)?;
            let flags = self.primitive_with_hint(flags, true, host)?;
            let flags = self.regexp_capture_primitive(flags, &mut owned)?;
            let count = source.string_length().unwrap().checked_add(flags.string_length().unwrap())
                .and_then(|n| n.checked_add(2)).ok_or_else(|| self.string_limit_fault())?;
            let scan = count.checked_mul(2).ok_or_else(|| self.string_limit_fault())?;
            // Borrow captured exact code units through the bounded output
            // builder; no scalar repair or uncharged concatenation buffer.
            self.string_units_output(std::iter::once(0x2f).chain(FormatUnits::of(&source))
                .chain(std::iter::once(0x2f)).chain(FormatUnits::of(&flags)), count, scan, "RegExp formatting")
        })();
        let result = match self.value_bytes.checked_sub(owned) {
            Some(retained) => { self.value_bytes = retained; result }
            None => Err(Fault::new("RegExp formatting input refund accounting failed.")),
        };
        self.restore_transient_marker(marker);
        result
    }

    pub(super) fn regexp_source_value(&mut self, expression: &regexp::Regex) -> Result<Value, Fault> {
        if let Some(units) = &expression.source_units {
            self.string_from_units(units)
        } else {
            let bytes = expression.source.len();
            if bytes > self.limits.capacity.string_bytes {
                return Err(self.string_limit_fault());
            }
            self.work_as(bytes, WorkKind::ConversionOutput)?;
            let mut source = String::new();
            source.try_reserve_exact(bytes).map_err(|_| Fault::new("RegExp source allocation failed."))?;
            source.push_str(&expression.source);
            Ok(Value::String(source))
        }
    }

    // Function-call identity selection precedes the existing allocation path.
    // IsRegExp observes the actual well-known symbol, including on nonbranded
    // objects, and is required even when explicit flags suppress the shortcut.
    pub(super) fn regexp_call(&mut self, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        let pattern = args.first().unwrap_or(&Value::Undefined);
        let marker = self.inhibit_transient_collection();
        let result = (|| {
            let is_regexp = self.string_predicate_is_regexp(pattern, host)?;
            if is_regexp && matches!(args.get(1), None | Some(Value::Undefined)) {
                // A Symbol.match getter may revoke current-Window access.
                self.reject_foreign_window(pattern, host)?;
                let constructor = self.read_property(pattern, "constructor", host)?;
                if matches!(constructor, Value::Function(id) if Some(id) == self.regexp_constructor) {
                    return self.copy_value(pattern);
                }
            }
            self.regexp_create_from_arguments(args, is_regexp, self.regexp_constructor, host)
        })();
        self.restore_transient_marker(marker);
        result
    }

    #[cfg(test)]
    pub(super) fn regexp_construct(&mut self, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        self.regexp_construct_target(args, None, host)
    }

    pub(super) fn regexp_construct_target(&mut self, args: &[Value], new_target: Option<usize>, host: &mut dyn Host) -> Result<Value, Fault> {
        let pattern = args.first().unwrap_or(&Value::Undefined);
        let marker = self.inhibit_transient_collection();
        let result = (|| {
            let is_regexp = self.string_predicate_is_regexp(pattern, host)?;
            self.regexp_create_from_arguments(args, is_regexp, new_target, host)
        })();
        self.restore_transient_marker(marker);
        result
    }

    // Select both arguments before converting either. An unbranded RegExp-like
    // object's flags getter can change the later source conversion.
    fn regexp_create_from_arguments(&mut self, args: &[Value], is_regexp: bool, new_target: Option<usize>, host: &mut dyn Host) -> Result<Value, Fault> {
        let pattern = args.first().unwrap_or(&Value::Undefined);
        let flags = args.get(1).unwrap_or(&Value::Undefined);
        let mut existing = match pattern { Value::Object(id) => self.object(*id)?.regexp.clone(), _ => None };
        if matches!(flags, Value::Undefined) {
            if let Some(existing) = existing.take() {
                let prototype = self.builtin_instance_prototype(new_target, |r| r.regexp_prototype.map(Ordinary::Object), host);
                return match prototype {
                    Ok(prototype) => self.regexp_object_with_prototype(existing, prototype),
                    Err(error) => {
                        // The getter may recompile the original and leave
                        // this snapshot as the displaced matcher's last owner.
                        if Rc::strong_count(&existing) == 1 { self.release_regexp(existing.retained_bytes)?; }
                        Err(error)
                    }
                };
            }
        }
        let branded = existing.is_some();
        let mut owned = 0usize;
        let result = (|| {
            let pattern = if let Some(existing) = existing {
                // Drop the matcher snapshot with this source copy, before a
                // flags hook can replace the original object's last owner.
                self.regexp_source_value(&existing)?
            } else if is_regexp {
                self.reject_foreign_window(pattern, host)?;
                self.read_property(pattern, "source", host)?
            } else { self.regexp_copy_argument(pattern)? };
            let pattern_backing = self.regexp_selected_backing(&pattern, &mut owned)?;
            let flags = if !branded && is_regexp && matches!(flags, Value::Undefined) {
                let receiver = args.first().unwrap_or(&Value::Undefined);
                self.reject_foreign_window(receiver, host)?;
                self.read_property(receiver, "flags", host)?
            } else { self.regexp_copy_argument(flags)? };
            let flags_backing = self.regexp_selected_backing(&flags, &mut owned)?;
            let prototype = self.builtin_instance_prototype(new_target, |r| r.regexp_prototype.map(Ordinary::Object), host)?;
            let pattern = self.regexp_selected_text(pattern, pattern_backing, &mut owned, host)?;
            let flags = self.regexp_selected_text(flags, flags_backing, &mut owned, host)?;
            self.regexp_compile_captured(&pattern, &flags, 0).map(|expression| (expression, prototype))
        })();
        let result = match self.value_bytes.checked_sub(owned) {
            Some(retained) => { self.value_bytes = retained; result }
            None => Err(Fault::new("RegExp constructor input refund accounting failed.")),
        };
        // Captures and their charge end before callback-free initialization.
        // A fresh object's lastIndex store must not compete with dead inputs.
        result.and_then(|(expression, prototype)| self.regexp_object_with_prototype(expression, prototype))
    }

    fn regexp_copy_argument(&mut self, value: &Value) -> Result<Value, Fault> {
        if value.is_string() && value.bytes() > self.limits.capacity.string_bytes {
            return Err(self.string_limit_fault());
        }
        self.copy_value(value)
    }

    fn regexp_selected_backing(&mut self, value: &Value, owned: &mut usize) -> Result<usize, Fault> {
        let bytes = match value {
            Value::String(text) => text.capacity(),
            Value::StringUnits(units) => units.capacity().checked_mul(2)
                .ok_or_else(|| Fault::new("RegExp selected input backing overflow."))?,
            _ => 0,
        };
        self.regexp_input_workspace(bytes, owned)?;
        Ok(bytes)
    }

    fn regexp_selected_text(&mut self, value: Value, backing: usize, owned: &mut usize, host: &mut dyn Host) -> Result<Value, Fault> {
        // Transfer the selected primitive's backing to the existing checked
        // capture path; keep the other argument admitted across author hooks.
        self.value_bytes = self.value_bytes.checked_sub(backing)
            .ok_or_else(|| Fault::new("RegExp selected input transfer failed."))?;
        *owned = owned.checked_sub(backing)
            .ok_or_else(|| Fault::new("RegExp selected input ownership failed."))?;
        let value = if matches!(value, Value::Undefined) { Value::String(String::new()) }
            else { self.primitive_with_hint(value, true, host)? };
        self.regexp_capture_primitive(value, owned)
    }

    pub(super) fn regexp_factory(&mut self, args: &[Value]) -> Result<Value, Fault> {
        let expression = self.regexp_compile_expression(args, 0)?;
        self.regexp_object(expression)
    }

    // Parse and resource refusals precede publication. The lastIndex Set
    // follows publication and can throw without rolling the new matcher back.
    pub(super) fn regexp_compile(&mut self, id: usize, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        let marker = self.inhibit_transient_collection();
        let mut owned = 0usize;
        let result = (|| {
            let pattern = args.first().unwrap_or(&Value::Undefined);
            let flags = args.get(1).unwrap_or(&Value::Undefined);
            let existing = match pattern {
                Value::Object(pattern) => self.object(*pattern)?.regexp.clone(),
                _ => None,
            };
            let expression = if let Some(existing) = existing {
                if !matches!(flags, Value::Undefined) {
                    return Err(Fault::exception("TypeError", "RegExp compile flags must be undefined for a RegExp pattern."));
                }
                self.release_regexp(self.regexp_replacement_credit(id)?)?;
                existing
            } else {
                let pattern = self.regexp_compile_text(pattern, host, &mut owned)?;
                // Keep captured pattern storage admitted across flags hooks,
                // including hooks that recompile this same receiver.
                let flags = self.regexp_compile_text(flags, host, &mut owned)?;
                // Conversions can recompile this receiver. Credit only its
                // current, uniquely owned matcher after those callbacks.
                let credit = self.regexp_replacement_credit(id)?;
                self.regexp_compile_captured(&pattern, &flags, credit)?
            };
            self.objects[id].regexp = Some(expression);
            self.set_property_throw(id, "lastIndex".into(), Value::Number(0.0))?;
            Ok(Value::Object(id))
        })();
        let result = match self.value_bytes.checked_sub(owned) {
            Some(retained) => { self.value_bytes = retained; result }
            None => Err(Fault::new("RegExp compile input refund accounting failed.")),
        };
        self.restore_transient_marker(marker);
        result
    }

    fn regexp_compile_text(&mut self, value: &Value, host: &mut dyn Host, owned: &mut usize) -> Result<Value, Fault> {
        if value.is_string() && value.bytes() > self.limits.capacity.string_bytes {
            return Err(self.string_limit_fault());
        }
        let value = self.copy_value(value)?;
        let value = if matches!(value, Value::Undefined) { Value::String(String::new()) }
            else { self.primitive_with_hint(value, true, host)? };
        self.regexp_capture_primitive(value, owned)
    }

    // The caller owns conversion order and its undefined semantics. This
    // helper admits only the captured primitive's actual formatted backing.
    fn regexp_capture_primitive(&mut self, value: Value, owned: &mut usize) -> Result<Value, Fault> {
        let prior = *owned;
        if let Value::BigInt(digits) = &value {
            if digits.len() > self.limits.capacity.string_bytes { return Err(self.string_limit_fault()); }
            self.regexp_input_workspace(digits.len(), owned)?;
        }
        let text = if value.is_string() { self.checked_value(value)? }
            else { self.string_primitive_text(value)? };
        let backing = match &text {
            Value::String(text) => text.capacity(),
            Value::StringUnits(units) => units.capacity().checked_mul(2)
                .ok_or_else(|| Fault::new("RegExp captured input backing overflow."))?,
            _ => unreachable!(),
        };
        let admitted = *owned - prior;
        if backing > admitted { self.regexp_input_workspace(backing - admitted, owned)?; }
        else if backing < admitted { self.value_bytes -= admitted - backing; *owned -= admitted - backing; }
        Ok(text)
    }

    // Capture already owns these exact strings. Borrow them into the
    // compiler rather than making another unadmitted pattern/flags pair.
    fn regexp_compile_captured(&mut self, pattern: &Value, flags: &Value, credit: usize) -> Result<Rc<regexp::Regex>, Fault> {
        match pattern {
            Value::String(_) => self.work(pattern.bytes())?,
            Value::StringUnits(_) => self.work_as(pattern.bytes().saturating_mul(3), WorkKind::ConversionOutput)?,
            _ => unreachable!(),
        }
        self.work(flags.bytes())?;
        let Value::String(flags) = flags else {
            return Err(Fault::exception("SyntaxError", "Invalid regular-expression flag."));
        };
        self.work(pattern.bytes().saturating_add(flags.len()))?;
        let expression = match pattern {
            Value::String(pattern) => regexp::Regex::compile(pattern, flags, &mut self.regexp_work),
            Value::StringUnits(pattern) => regexp::Regex::compile_units(pattern, flags, &mut self.regexp_work),
            _ => unreachable!(),
        }.map_err(Self::regexp_fault)?;
        self.regexp_retain_compiled(expression, credit)
    }

    fn regexp_replacement_credit(&self, id: usize) -> Result<usize, Fault> {
        Ok(self.object(id)?.regexp.as_ref()
            .filter(|expression| Rc::strong_count(expression) == 1)
            .map_or(0, |expression| expression.retained_bytes))
    }

    pub(super) fn release_regexp(&mut self, bytes: usize) -> Result<(), Fault> {
        self.retained_regexp = self.retained_regexp.checked_sub(bytes)
            .ok_or_else(|| Fault::new("Retained RegExp accounting underflow."))?;
        Ok(())
    }

    fn regexp_compile_expression(&mut self, args: &[Value], credit: usize) -> Result<Rc<regexp::Regex>, Fault> {
        enum Pattern { Scalar(String), Units(Vec<u16>) }
        let pattern = args.first().unwrap_or(&Value::Undefined);
        let flags = args.get(1).unwrap_or(&Value::Undefined);
        let existing = match pattern {
            Value::Object(id) => self.object(*id)?.regexp.clone(),
            _ => None,
        };
        let pattern = if let Some(existing) = &existing {
            if let Some(units) = &existing.source_units {
                self.work_as(units.len().saturating_mul(2), WorkKind::ValueCopy)?;
                Pattern::Units(units.clone())
            } else {
                Pattern::Scalar(existing.source.clone())
            }
        } else if matches!(pattern, Value::Undefined) {
            Pattern::Scalar(String::new())
        } else if matches!(pattern, Value::StringUnits(_)) {
            Pattern::Units(self.string_units_for_value(pattern)?)
        } else {
            pattern.primitive()?;
            self.work(pattern.bytes())?;
            Pattern::Scalar(pattern.script_text()?)
        };
        let flags = if matches!(flags, Value::Undefined) {
            existing.as_ref().map_or(String::new(), |regex| regex.flags.text())
        } else {
            flags.primitive()?;
            self.work(flags.bytes())?;
            if matches!(flags, Value::StringUnits(_)) {
                return Err(Fault::exception("SyntaxError", "Invalid regular-expression flag."));
            }
            flags.script_text()?
        };
        let expression = match pattern {
            Pattern::Scalar(pattern) => {
                self.work(pattern.len().saturating_add(flags.len()))?;
                regexp::Regex::compile(&pattern, &flags, &mut self.regexp_work)
            }
            Pattern::Units(pattern) => {
                self.work(pattern.len().saturating_mul(2).saturating_add(flags.len()))?;
                regexp::Regex::compile_units(&pattern, &flags, &mut self.regexp_work)
            }
        }.map_err(Self::regexp_fault)?;
        self.regexp_retain_compiled(expression, credit)
    }

    fn regexp_retain_compiled(&mut self, expression: regexp::Regex, credit: usize) -> Result<Rc<regexp::Regex>, Fault> {
        let expression = Rc::new(expression);
        let prior = self.retained_regexp;
        self.release_regexp(credit)?;
        if let Err(error) = self.retain_regexp(expression.retained_bytes) {
            self.retained_regexp = prior;
            return Err(error);
        }
        Ok(expression)
    }

    // Result material comes from the matched code units, including halves of
    // a scalar pair, rather than a repaired scalar approximation.
    fn regexp_array_units(&mut self, found: &regexp::Match, input: &[u16], original: impl FnOnce(&mut Self) -> Result<Value, Fault>) -> Result<Value, Fault> {
        // All current native input thunks and result stores run no author
        // code. A refused result must retain neither its array nor dictionary.
        let checkpoint = (self.objects.checkpoint(), self.properties, self.value_bytes);
        let mut rollback_bytes = checkpoint.2;
        let result = (|| {
            let id = self.new_object(Some(found.captures.len()))?;
            for (index, capture) in found.captures.iter().enumerate() {
                let value = if let Some((start, end)) = capture {
                    self.string_from_units(&input[*start..*end])?
                } else { Value::Undefined };
                self.store_property(id, index.to_string(), value, Some((true, true, true)))?;
            }
            self.store_property(id, "index".into(), Value::Number(found.start() as f64), Some((true, true, true)))?;
            let prefix_bytes = self.value_bytes.checked_sub(checkpoint.2)
                .ok_or_else(|| Fault::new("RegExp result prefix accounting failed."))?;
            let original = original(self);
            // A scalar thunk transfers captured backing out of outer `owned`;
            // a refused raw copy can leave newly reserved workspace in it.
            // Preserve either movement before propagating even a thunk error.
            rollback_bytes = self.value_bytes.checked_sub(prefix_bytes)
                .ok_or_else(|| Fault::new("RegExp result input accounting failed."))?;
            self.set_property_throw(id, "input".into(), original?)?;
            let groups = self.regexp_named_groups(found, input)?;
            self.set_property_throw(id, "groups".into(), groups)?;
            if found.has_indices {
                let indices = self.regexp_match_indices(found)?;
                self.store_property(id, "indices".into(), indices, Some((true, true, true)))?;
            }
            Ok(Value::Object(id))
        })();
        if result.is_err() {
            self.objects.roll_back(&checkpoint.0, &mut self.free_objects);
            self.properties = checkpoint.1;
            self.value_bytes = rollback_bytes;
        }
        result
    }

    // The outer callback-free result transaction owns every fresh pair and
    // dictionary. Named entries alias numbered pairs rather than equal ranges.
    fn regexp_match_indices(&mut self, found: &regexp::Match) -> Result<Value, Fault> {
        let id = self.new_object(Some(found.captures.len()))?;
        for (index, capture) in found.captures.iter().enumerate() {
            let value = if let Some((start, end)) = capture {
                let pair = self.new_object(Some(2))?;
                self.store_property(pair, "0".into(), Value::Number(*start as f64), Some((true, true, true)))?;
                self.store_property(pair, "1".into(), Value::Number(*end as f64), Some((true, true, true)))?;
                Value::Object(pair)
            } else { Value::Undefined };
            self.store_property(id, index.to_string(), value, Some((true, true, true)))?;
        }
        let groups = if found.named_captures.is_empty() { Value::Undefined } else {
            let groups = self.new_object(None)?;
            self.objects[groups].prototype = None;
            for (name, index) in &found.named_captures {
                let value = self.get_property(id, &index.to_string())?;
                self.store_property(groups, name.clone(), value, Some((true, true, true)))?;
            }
            Value::Object(groups)
        };
        self.store_property(id, "groups".into(), groups, Some((true, true, true)))?;
        Ok(Value::Object(id))
    }

    fn regexp_input_workspace(&mut self,bytes:usize,owned:&mut usize)->Result<(),Fault>{
        let next=self.value_bytes.checked_add(bytes).filter(|n|*n<=self.limits.heap.retained_values)
            .ok_or_else(||Fault::new("RegExp input workspace limit reached."))?;
        let total=owned.checked_add(bytes).ok_or_else(||Fault::new("RegExp input workspace accounting overflow."))?;
        self.value_bytes=next;*owned=total;Ok(())
    }

    // ECMA-262 RegExp.prototype[@@search]. Each callback boundary precedes
    // another checked Get/Set/Call; restoration is only on normal exec return.
    pub(super) fn regexp_symbol_search(&mut self, receiver: Value, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        if !matches!(receiver, Value::Object(_) | Value::Function(_) | Value::Host(_)) {
            return Err(Fault::exception("TypeError", "RegExp search requires an object receiver."));
        }
        self.reject_foreign_window(&receiver, host)?;
        let marker = self.inhibit_transient_collection();
        let mut input_owned = 0usize;
        let mut previous_owned = 0usize;
        let result = (|| {
            let input = self.copy_value(args.first().unwrap_or(&Value::Undefined))?;
            let input = self.primitive_with_hint(input, true, host)?;
            let input = self.regexp_capture_primitive(input, &mut input_owned)?;
            self.reject_foreign_window(&receiver, host)?;
            let previous = self.read_property(&receiver, "lastIndex", host)?;
            // Keep owned string backing admitted across exec hooks. BigInt
            // retains its existing shared Arc and needs no duplicated backing.
            let backing = match &previous {
                Value::String(s) => s.capacity(),
                Value::StringUnits(u) => u.capacity().checked_mul(2).ok_or_else(||Fault::new("RegExp search snapshot backing overflow."))?,
                _ => 0,
            };
            self.regexp_input_workspace(backing, &mut previous_owned)?;
            if !super::prototypes::same_value(&previous, &Value::Number(0.0)) {
                self.array_strict_native_set(&receiver, "lastIndex".into(), Value::Number(0.0), host)?;
            }
            self.reject_foreign_window(&receiver, host)?;
            let exec = self.read_property(&receiver, "exec", host)?;
            self.reject_foreign_window(&receiver, host)?;
            let native = matches!(exec, Value::Function(function) if matches!(self.functions.get(function),Some(Function::Native(Builtin::RegExpMethod("exec")))))
                || !matches!(exec, Value::Function(_));
            let result = if let Value::Function(function) = exec {
                if native {
                    self.regexp_native_exec_result(function, receiver.clone(), input, "search", &mut input_owned, host)?
                } else { self.call_value(Value::Function(function), &[input], receiver.clone(), host)? }
            } else {
                let Value::Object(id) = receiver else {
                    return Err(Fault::exception("TypeError", "RegExp exec requires an internal matcher."));
                };
                if self.object(id)?.regexp.is_none() { return Err(Fault::exception("TypeError", "RegExp exec requires an internal matcher.")); }
                self.regexp_match_converted(receiver.clone(), "search", input, &mut input_owned, host)?
            };
            self.regexp_search_refund(&mut input_owned)?;
            if !native && !matches!(result, Value::Null | Value::Object(_) | Value::Function(_) | Value::Host(_)) {
                return Err(Fault::exception("TypeError", "RegExp exec must return an object or null."));
            }
            self.reject_foreign_window(&receiver, host)?;
            let unchanged = {
                let current = self.read_property(&receiver, "lastIndex", host)?;
                super::prototypes::same_value(&current, &previous)
            };
            if !unchanged {
                // This exact live own-data route moves the snapshot into the
                // property. No author hook can intervene before the same Set.
                // Accessors, proxies, hosts and deferred values keep their
                // reservation across their real callback/copy boundaries.
                if let Some(ordinary) = Ordinary::from_value(&receiver) {
                    let object = self.object(self.ordinary_id(ordinary)?)?;
                    if object.proxy.is_none() && !object.window_named_properties
                        && object.properties.get("lastIndex").is_some_and(|p|p.writable && p.accessor.is_none() && p.getter.is_none() && matches!(p.value, StoredValue::Value(_))) {
                        self.regexp_search_refund(&mut previous_owned)?;
                    }
                }
                self.array_strict_native_set(&receiver, "lastIndex".into(), previous, host)?;
            } else { drop(previous); }
            self.regexp_search_refund(&mut previous_owned)?;
            if matches!(result, Value::Null) { return Ok(Value::Number(-1.0)); }
            if native { return Ok(result); }
            self.reject_foreign_window(&result, host)?;
            self.read_property(&result, "index", host)
        })();
        let refund = self.regexp_search_refund(&mut input_owned).and_then(|_|self.regexp_search_refund(&mut previous_owned));
        self.restore_transient_marker(marker);
        refund?;
        result
    }

    fn regexp_search_refund(&mut self, owned: &mut usize) -> Result<(), Fault> {
        self.value_bytes = self.value_bytes.checked_sub(*owned).ok_or_else(||Fault::new("RegExp search snapshot refund accounting failed."))?;
        *owned = 0;
        Ok(())
    }

    pub(super) fn regexp_test_value(&mut self, receiver: Value, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        if !matches!(receiver, Value::Object(_) | Value::Function(_) | Value::Host(_)) {
            return Err(Fault::exception("TypeError", "RegExp.prototype.test requires an object receiver."));
        }
        self.reject_foreign_window(&receiver, host)?;
        let marker = self.inhibit_transient_collection();
        let result = self.regexp_method_dispatch(receiver, "test", args, true, host);
        self.restore_transient_marker(marker);
        result
    }

    pub(super) fn regexp_method(&mut self, id: usize, method: &str, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        self.regexp_method_dispatch(Value::Object(id), method, args, false, host)
    }

    fn regexp_method_dispatch(&mut self, receiver: Value, method: &str, args: &[Value], protocol: bool, host: &mut dyn Host) -> Result<Value, Fault> {
        let mut owned=0usize;
        let result=(||{
            // Author conversion remains before the live lastIndex read. Only
            // our captured text and staging are refunded after execution.
            let source=args.first().unwrap_or(&Value::Undefined);
            if source.is_string() && source.bytes()>self.limits.capacity.string_bytes{return Err(self.string_limit_fault());}
            let value=self.copy_value(source)?;
            let value=self.primitive_with_hint(value,true,host)?;
            self.work_as(value.bytes().saturating_mul(3),WorkKind::StringMethodInput)?;
            if let Value::BigInt(digits)=&value {
                if digits.len()>self.limits.capacity.string_bytes{return Err(self.string_limit_fault());}
                self.regexp_input_workspace(digits.len(),&mut owned)?;
            }
            if value.is_string() && value.bytes()>self.limits.capacity.string_bytes{return Err(self.string_limit_fault());}
            let original=if value.is_string(){value}else{self.string_primitive_text(value)?};
            let backing=match &original {
                Value::String(s)=>s.capacity(),
                Value::StringUnits(u)=>u.capacity().checked_mul(2).ok_or_else(||Fault::new("RegExp input backing overflow."))?,
                _=>unreachable!(),
            };
            if backing>owned{self.regexp_input_workspace(backing-owned,&mut owned)?;}
            else if backing<owned{self.value_bytes-=owned-backing;owned=backing;}
            if protocol {
                // ECMA-262 RegExpExec: conversion finishes before this Get.
                // Revalidate native receivers after each author-code boundary.
                self.reject_foreign_window(&receiver, host)?;
                let exec = self.read_property(&receiver, "exec", host)?;
                if matches!(exec, Value::Function(_)) {
                    self.reject_foreign_window(&receiver, host)?;
                    if let Value::Function(function) = &exec {
                        if matches!(self.functions.get(*function), Some(Function::Native(Builtin::RegExpMethod("exec")))) {
                            return self.regexp_native_exec_result(*function, receiver, original, "test", &mut owned, host);
                        }
                    }
                    let result = self.call_value(exec, &[original], receiver, host)?;
                    return match result {
                        Value::Null => Ok(Value::Bool(false)),
                        Value::Object(_) | Value::Function(_) | Value::Host(_) => Ok(Value::Bool(true)),
                        _ => Err(Fault::exception("TypeError", "RegExp exec must return an object or null.")),
                    };
                }
            }
            self.regexp_match_converted(receiver, method, original, &mut owned, host)
        })();
        self.value_bytes=self.value_bytes.checked_sub(owned).ok_or_else(||Fault::new("RegExp input workspace refund accounting failed."))?;
        result
    }

    // Only the immutable native exec identity can discard its match result.
    // Keep real call admission, roots, callee realm and nested depth guards;
    // custom/bound/wrapped exec functions still take the ordinary Call path.
    fn regexp_native_exec_result(&mut self, function: usize, receiver: Value, original: Value, method: &str, owned: &mut usize, host: &mut dyn Host) -> Result<Value, Fault> {
        let arguments = [original];
        let marker = self.publish_call_inputs(&Value::Function(function), &receiver, &arguments)?;
        self.inhibit_transient_collection_for("native-call");
        let previous_caller = self.native_access_caller;
        if previous_caller.is_none() { self.native_access_caller = Some(self.browser_global.map(|(window, _)| window)); }
        let realm = self.function_realms[function];
        let result = self.with_intrinsic_realm(realm, |runtime| {
            runtime.preflight_call_value(&Value::Function(function), &arguments, &receiver)?;
            runtime.check_native_call_stack("Function call")?;
            runtime.call_depth += 1;
            let [original] = arguments;
            let result = runtime.regexp_match_converted(receiver, method, original, owned, host);
            runtime.call_depth -= 1;
            result
        });
        self.native_access_caller = previous_caller;
        self.restore_transient_marker(marker);
        result
    }

    fn regexp_match_converted(&mut self, receiver: Value, method: &str, original: Value, owned: &mut usize, host: &mut dyn Host) -> Result<Value, Fault> {
            let backing = match &original {
                Value::String(text) => text.capacity(),
                Value::StringUnits(units) => units.capacity().checked_mul(2).ok_or_else(|| Fault::new("RegExp input backing overflow."))?,
                _ => unreachable!(),
            };
            let Value::Object(id) = receiver else {
                return Err(Fault::exception("TypeError", "RegExp method requires a RegExp receiver."));
            };
            if self.object(id)?.regexp.is_none() {
                return Err(Fault::exception("TypeError", "RegExp method requires a RegExp receiver."));
            }
            // Matcher-only scalar staging must not suppress the observable
            // index conversion or its abrupt completion and author effects.
            let index = self.regexp_last_index_number(id, host)?;
            match original {
                Value::String(text)=>{
                    let mut count=0usize;
                    for _ in text.encode_utf16(){self.step()?;count=count.checked_add(1).ok_or_else(||Fault::new("RegExp input unit count overflow."))?;}
                    let bytes=count.checked_mul(2).ok_or_else(||Fault::new("RegExp input staging size overflow."))?;
                    self.work_as(bytes,WorkKind::ConversionOutput)?;
                    self.regexp_input_workspace(bytes,owned)?;
                    let mut input=Vec::new();
                    input.try_reserve_exact(count).map_err(|_|Fault::new("RegExp input staging allocation failed."))?;
                    let actual=input.capacity().checked_mul(2).ok_or_else(||Fault::new("RegExp input staging backing overflow."))?;
                    if actual>bytes{self.regexp_input_workspace(actual-bytes,owned)?;}
                    for unit in text.encode_utf16(){self.step()?;input.push(unit);}
                    self.regexp_exec_or_test(id,method,&input,index,|runtime|{
                        // The property store takes this allocation; stop charging
                        // it as temporary before the store admits its value.
                        runtime.value_bytes=runtime.value_bytes.checked_sub(backing).ok_or_else(||Fault::new("RegExp input transfer accounting failed."))?;
                        *owned-=backing;
                        Ok(Value::String(text))
                    })
                }
                Value::StringUnits(units)=>self.regexp_exec_or_test(id,method,&units,index,|runtime|{
                    let bytes=units.len().checked_mul(2).ok_or_else(||Fault::new("RegExp result input size overflow."))?;
                    runtime.work_as(bytes,WorkKind::ValueCopy)?;
                    runtime.regexp_input_workspace(bytes,owned)?;
                    let mut copy=Vec::new();
                    copy.try_reserve_exact(units.len()).map_err(|_|Fault::new("RegExp result input allocation failed."))?;
                    let actual=copy.capacity().checked_mul(2).ok_or_else(||Fault::new("RegExp result input backing overflow."))?;
                    if actual>bytes{runtime.regexp_input_workspace(actual-bytes,owned)?;}
                    for unit in &units{runtime.step()?;copy.push(*unit);}
                    runtime.value_bytes=runtime.value_bytes.checked_sub(actual).ok_or_else(||Fault::new("RegExp input transfer accounting failed."))?;
                    *owned-=actual;
                    Ok(Value::StringUnits(copy))
                }),
                _=>unreachable!(),
            }
    }

    fn regexp_exec_or_test(
        &mut self, id: usize, method: &str, input: &[u16], index: f64, original: impl FnOnce(&mut Self) -> Result<Value, Fault>,
    ) -> Result<Value, Fault> {
        let found = self.regexp_run_at(id, input, index)?;
        if method == "test" { return Ok(Value::Bool(found.is_some())); }
        if method == "search" { return Ok(found.map_or(Value::Null, |found|Value::Number(found.start() as f64))); }
        match found {
            Some(found) => self.regexp_array_units(&found, input, original),
            None => Ok(Value::Null),
        }
    }

    pub(super) fn regexp_string_method(&mut self, text: &str, method: &str, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        if method=="replace" {return self.string_replace_value(Value::String(text.to_owned()),args,false,host);}
        self.work_as(text.len().saturating_mul(3), WorkKind::StringMethodInput)?;
        let input: Vec<_> = text.encode_utf16().collect();
        self.regexp_search_or_match_units(&input, method, args, || Value::String(text.to_owned()))
    }

    pub(super) fn regexp_string_method_units(&mut self, input: &[u16], method: &str, args: &[Value], _host: &mut dyn Host) -> Result<Value, Fault> {
        self.work_as(input.len().saturating_mul(3), WorkKind::StringMethodInput)?;
        if method == "replace" {
            return Err(Fault::new("String replacement containing unpaired UTF-16 units is not implemented."));
        }
        self.regexp_search_or_match_units(input, method, args, || Value::StringUnits(input.to_vec()))
    }

    fn regexp_search_or_match_units(&mut self, input: &[u16], method: &str, args: &[Value], original: impl FnOnce() -> Value) -> Result<Value, Fault> {
        let pattern = args.first().unwrap_or(&Value::Undefined);
        let id = match pattern {
            Value::Object(id) if self.object(*id)?.regexp.is_some() => *id,
            _ => {
                let Value::Object(id) = self.regexp_factory(std::slice::from_ref(pattern))? else { unreachable!() };
                id
            }
        };
        let expression = self.object(id)?.regexp.clone().unwrap();
        if method == "search" {
            let found = expression.find(input, 0, expression.flags.sticky, &mut self.regexp_work).map_err(Self::regexp_fault)?;
            return Ok(Value::Number(found.as_ref().map_or(-1.0, |found| found.start() as f64)));
        }
        if !expression.flags.global {
            return if let Some(found) = self.regexp_run(id, input)? {
                self.regexp_array_units(&found, input, |_| Ok(original()))
            } else { Ok(Value::Null) };
        }
        self.set_property_throw(id, "lastIndex".into(), Value::Number(0.0))?;
        let mut matches = Vec::new();
        while let Some(found) = self.regexp_run(id, input)? {
            if matches.len() == self.limits.heap.array_length {
                return Err(Fault::new(format!("Array length limit reached ({}).", self.limits.heap.array_length)));
            }
            matches.push(self.string_from_units(&input[found.start()..found.end()])?);
            if found.start() == found.end() {
                let next = regexp::advance_string_index(input, found.end(), expression.flags.unicode);
                self.set_property_throw(id, "lastIndex".into(), Value::Number(next as f64))?;
            }
        }
        if matches.is_empty() { Ok(Value::Null) } else { self.array_from_values(&matches) }
    }
}

#[cfg(test)]
#[path = "regexp_utf16_value_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "regexp_capture_result_tests.rs"]
mod capture_result_tests;

#[cfg(test)]
#[path = "regexp_result_rollback_tests.rs"]
mod result_rollback_tests;

#[cfg(test)]
#[path = "regexp_match_indices_tests.rs"]
mod match_indices_tests;

#[cfg(test)]
#[path = "regexp_symbol_search_tests.rs"]
mod symbol_search_tests;
