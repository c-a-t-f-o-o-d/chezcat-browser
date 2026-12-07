//! Original bounded forward and reverse search over exact UTF-16 code units.
//! https://tc39.es/ecma262/#sec-string.prototype.lastindexof
//! https://tc39.es/ecma262/#sec-string.prototype.indexof
use super::{bounded_index, Fault, Host, Runtime, Value, WorkKind};

#[derive(Clone,Copy)]
enum Input<'a> { Scalar(&'a str), Units(&'a [u16]) }
impl Input<'_> {
    fn bytes(self)->usize {match self {Self::Scalar(s)=>s.len(),Self::Units(s)=>s.len().saturating_mul(2)}}
    fn len(self)->usize {match self {Self::Scalar(s)=>s.encode_utf16().count(),Self::Units(s)=>s.len()}}
}

impl Runtime {
    #[cfg(test)]
    pub(super) fn string_last_index_of(&mut self,receiver:&str,args:&[Value],host:&mut dyn Host)->Result<Value,Fault> {
        self.string_search_input(Input::Scalar(receiver),args,true,host)
    }

    pub(super) fn string_last_index_value(&mut self,receiver:&Value,args:&[Value],host:&mut dyn Host)->Result<Value,Fault> {
        self.string_index_value(receiver,args,true,host)
    }

    pub(super) fn string_index_value(&mut self,receiver:&Value,args:&[Value],reverse:bool,host:&mut dyn Host)->Result<Value,Fault> {
        let input=match receiver {
            Value::String(s)=>Input::Scalar(s),Value::StringUnits(s)=>Input::Units(s),
            _=>return Err(Fault::new("String search requires an already converted string.")),
        };
        self.string_search_input(input,args,reverse,host)
    }

    fn search_workspace(&mut self,bytes:usize,owned:&mut usize)->Result<(),Fault> {
        let next=self.value_bytes.checked_add(bytes).filter(|next|*next<=self.limits.heap.retained_values)
            .ok_or_else(||Fault::new("String search workspace limit reached."))?;
        let next_owned=owned.checked_add(bytes).ok_or_else(||Fault::new("String search workspace accounting overflow."))?;
        self.value_bytes=next;*owned=next_owned;Ok(())
    }

    fn search_units(&mut self,input:Input<'_>,owned:&mut usize)->Result<Vec<u16>,Fault> {
        let count=input.len();
        let bytes=count.checked_mul(2).ok_or_else(||Fault::new("String search workspace size overflow."))?;
        self.work_as(bytes,WorkKind::StringMethodInput)?;
        self.search_workspace(bytes,owned)?;
        let mut units=Vec::new();
        units.try_reserve_exact(count).map_err(|_|Fault::new("String search input reservation failed."))?;
        let actual=units.capacity().checked_mul(2).ok_or_else(||Fault::new("String search allocation size overflow."))?;
        if actual>bytes {self.search_workspace(actual-bytes,owned)?;}
        match input {
            Input::Scalar(text)=>for unit in text.encode_utf16(){self.step()?;units.push(unit);},
            Input::Units(source)=>{self.step()?;units.extend_from_slice(source);}
        }
        Ok(units)
    }

    fn string_search_input(&mut self,receiver:Input<'_>,args:&[Value],reverse:bool,host:&mut dyn Host)->Result<Value,Fault> {
        self.work_as(receiver.bytes().saturating_mul(3),WorkKind::StringMethodInput)?;
        let mut owned=0usize;
        let result=(|| {
            // Receiver conversion is complete. Preserve its immutable exact
            // value while the search and numeric-position hooks run in order.
            let value=self.copy_value(args.first().unwrap_or(&Value::Undefined))?;
            let value=self.primitive_with_hint(value,true,host)?;
            let bytes=if value.is_string(){value.bytes()}else{64};
            self.work_as(bytes,WorkKind::ConversionOutput)?;
            let search=if value.is_string(){value}else{Value::String(value.script_text()?)};
            let search=self.checked_value(search)?;
            let backing=match &search {
                Value::String(s)=>s.capacity(),Value::StringUnits(s)=>s.capacity().checked_mul(2)
                    .ok_or_else(||Fault::new("String search capture size overflow."))?,_=>unreachable!(),
            };
            // This owned conversion survives position callbacks and nested
            // searches, so its actual backing shares retained admission.
            self.search_workspace(backing,&mut owned)?;
            let position=self.binary_number(args.get(1).unwrap_or(&Value::Undefined),host)?;
            self.work_as(search.bytes().saturating_mul(2),WorkKind::StringMethodInput)?;
            let pattern=match &search {Value::String(s)=>Input::Scalar(s),Value::StringUnits(s)=>Input::Units(s),_=>unreachable!()};
            let Some(max_start)=receiver.len().checked_sub(pattern.len())else{return Ok(Value::Number(-1.0));};
            let start=if reverse {
                if position.is_nan(){max_start}else{bounded_index(position,max_start)}
            } else { bounded_index(position,receiver.len()) };
            if start>max_start{return Ok(Value::Number(-1.0));}
            if pattern.len()==0{return Ok(Value::Number(start as f64));}
            let units=self.search_units(receiver,&mut owned)?;
            let needle=self.search_units(pattern,&mut owned)?;
            let candidates=if reverse {start.saturating_add(1)}else{max_start-start+1};
            for offset in 0..candidates {
                let at=if reverse {start-offset}else{start+offset};
                self.step()?;
                self.work(needle.len().saturating_mul(2))?;
                if units[at..at+needle.len()]==needle{return Ok(Value::Number(at as f64));}
            }
            Ok(Value::Number(-1.0))
        })();
        // Refund this operation's captures and workspaces only. Author
        // publications and nested-call accounting remain committed.
        self.value_bytes=self.value_bytes.checked_sub(owned)
            .ok_or_else(||Fault::new("String search workspace refund failed."))?;
        result
    }
}

impl Runtime {
    /// IsRegExp precedes search-string and position conversion. Match uses an
    /// actual well-known symbol; a Proxy never inherits its target's brand.
    fn string_predicate_is_regexp(&mut self, value: &Value, host: &mut dyn Host) -> Result<bool, Fault> {
        if !matches!(value, Value::Object(_) | Value::Function(_) | Value::Host(_)) { return Ok(false); }
        self.reject_foreign_window(value, host)?;
        self.ensure_global_intrinsics("Symbol")?;
        let key = self.symbol_match.ok_or_else(|| Fault::new("Symbol.match identity is unavailable."))?;
        let marker = self.inhibit_transient_collection();
        let result = (|| {
            let receiver = self.copy_value(value)?;
            let matcher = self.get_symbol_property(receiver, key, host)?;
            if !matches!(matcher, Value::Undefined) { return Ok(matcher.truthy()); }
            match value {
                Value::Object(id) => Ok(self.object(*id)?.regexp.is_some()),
                _ => Ok(false),
            }
        })();
        self.restore_transient_marker(marker);
        result
    }

    /// Exact UTF-16 predicates with observable conversion and checked scratch.
    pub(super) fn string_predicate_value(&mut self,receiver:&Value,method:&str,args:&[Value],host:&mut dyn Host)->Result<Value,Fault> {
        let input=match receiver {
            Value::String(s)=>Input::Scalar(s),Value::StringUnits(s)=>Input::Units(s),
            _=>return Err(Fault::new("String predicate requires an already converted string.")),
        };
        self.work_as(input.bytes().saturating_mul(3),WorkKind::StringMethodInput)?;
        let mut owned=0usize;
        let result=(|| {
            let value=self.copy_value(args.first().unwrap_or(&Value::Undefined))?;
            if self.string_predicate_is_regexp(&value,host)? {
                return Err(Fault::exception("TypeError", "String search predicate does not accept a regular expression."));
            }
            let value=self.primitive_with_hint(value,true,host)?;
            // Reject Symbols before admitting conversion work. Already owned
            // strings need no allocating conversion; checked_value charges
            // their existing payload exactly once. BigInt stores decimal text,
            // so admit its full length before script_text allocates the copy.
            value.primitive()?;
            let search=match &value {
                Value::String(_)|Value::StringUnits(_)=>self.checked_value(value)?,
                // Number formatting has a fixed, bounded output. Charge its
                // actual result rather than a speculative constant allowance.
                Value::Number(_)=>self.checked_value(Value::String(value.script_text()?))?,
                _=>{
                    let bytes=match &value {
                        Value::BigInt(text)=>text.len(),Value::Undefined=>9,
                        Value::Null|Value::Bool(true)=>4,Value::Bool(false)=>5,
                        _=>unreachable!(),
                    };
                    if bytes>self.limits.capacity.string_bytes {
                        return Err(Fault::new(format!("String limit reached ({} KiB).",self.limits.capacity.string_bytes/1024)));
                    }
                    self.work_as(bytes,WorkKind::ConversionOutput)?;
                    // Size and conversion work were admitted before allocation;
                    // do not charge the same materialized output a second time.
                    Value::String(value.script_text()?)
                }
            };
            let backing=match &search {
                Value::String(s)=>s.capacity(),Value::StringUnits(s)=>s.capacity().checked_mul(2).ok_or_else(||Fault::new("String predicate capture size overflow."))?,_=>unreachable!(),
            };
            self.search_workspace(backing,&mut owned)?;
            let length=input.len();
            let number=if method=="endsWith"&&matches!(args.get(1),None|Some(Value::Undefined)){length as f64}
                else{self.binary_number(args.get(1).unwrap_or(&Value::Undefined),host)?};
            let position=bounded_index(number,length);
            self.work_as(search.bytes().saturating_mul(3),WorkKind::StringMethodInput)?;
            let pattern=match &search{Value::String(s)=>Input::Scalar(s),Value::StringUnits(s)=>Input::Units(s),_=>unreachable!()};
            let count=pattern.len();
            if count==0{return Ok(Value::Bool(true));}
            let start=match method {
                "endsWith"=>{let Some(start)=position.checked_sub(count)else{return Ok(Value::Bool(false));};start},
                "startsWith"|"includes"=>{if count>length-position{return Ok(Value::Bool(false));}position},
                _=>return Err(Fault::new("Unknown string predicate.")),
            };
            let units=self.search_units(input,&mut owned)?;
            let needle=self.search_units(pattern,&mut owned)?;
            let candidates=if method=="includes"{length-count-start+1}else{1};
            for offset in 0..candidates {
                self.step()?;
                self.work(count.saturating_mul(2))?;
                let at=start+offset;
                if units[at..at+count]==needle{return Ok(Value::Bool(true));}
            }
            Ok(Value::Bool(false))
        })();
        self.value_bytes=self.value_bytes.checked_sub(owned).ok_or_else(||Fault::new("String predicate workspace refund failed."))?;
        result
    }
}
