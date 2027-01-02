//! Checked output for HTML fragment serialization. Stay in UTF-8 until a
//! source contributes raw DOMString units, then retain the exact UTF-16.
use super::*;
use crate::dom_string::DomStringRef;

const SERIALIZATION_BATCH: usize = 4096;

pub(super) fn poll(state: &State) -> Result<(), String> {
    script_text_content::deadline(state)?;
    if state.execution_interrupt.as_ref().is_some_and(|signal| signal.is_cancelled()) {
        return Err("Script execution cancelled.".into());
    }
    Ok(())
}

pub(in crate::scripting) enum Markup {
    Scalar(String),
    Units(Vec<u16>),
    Request(RequestMarkup),
}

pub(in crate::scripting) struct RequestMarkup {
    bytes: Option<Vec<u8>>,
    length: usize,
    limit: usize,
    high_surrogate: Option<u16>,
}

impl RequestMarkup {
    pub(super) fn measure(limit: usize) -> Self {
        Self { bytes: None, length: 0, limit, high_surrogate: None }
    }

    pub(super) fn write(length: usize, room: usize) -> Result<Self, String> {
        if length > room {
            return Err("HTML request serialization exceeds its storage allowance.".into());
        }
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(length).map_err(|_| "Cannot reserve HTML request bytes.")?;
        if bytes.capacity() > room {
            return Err("HTML request serialization exceeds its storage allowance.".into());
        }
        Ok(Self { bytes: Some(bytes), length: 0, limit: length, high_surrogate: None })
    }

    fn push(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.length = self.length.checked_add(bytes.len()).filter(|&length| length <= self.limit)
            .ok_or("HTML request serialization exceeds the host string or storage limit.")?;
        if let Some(output) = &mut self.bytes {
            output.extend_from_slice(bytes);
        }
        Ok(())
    }

    fn flush_surrogate(&mut self) -> Result<(), String> {
        if self.high_surrogate.take().is_some() {
            self.push("�".as_bytes())?;
        }
        Ok(())
    }

    fn append(&mut self, state: &mut State, value: DomStringRef<'_>) -> Result<(), String> {
        state.work(value.logical_bytes())?;
        match value {
            DomStringRef::Scalar(text) => {
                self.flush_surrogate()?;
                self.push(text.as_bytes())
            }
            DomStringRef::Raw(units) => {
                for &unit in units {
                    let scalar = match (self.high_surrogate.take(), unit) {
                        (Some(high), 0xDC00..=0xDFFF) => {
                            let code = 0x10000 + ((u32::from(high) - 0xD800) << 10)
                                + (u32::from(unit) - 0xDC00);
                            char::from_u32(code).expect("paired UTF-16 surrogates")
                        }
                        (pending, unit) => {
                            if pending.is_some() {
                                self.push("�".as_bytes())?;
                            }
                            if (0xD800..=0xDBFF).contains(&unit) {
                                self.high_surrogate = Some(unit);
                                continue;
                            }
                            char::from_u32(u32::from(unit)).unwrap_or(char::REPLACEMENT_CHARACTER)
                        }
                    };
                    self.push(scalar.encode_utf8(&mut [0; 4]).as_bytes())?;
                }
                Ok(())
            }
        }
    }

    pub(super) fn measured(mut self) -> Result<usize, String> {
        self.flush_surrogate()?;
        Ok(self.length)
    }

    pub(super) fn finish(mut self) -> Result<Vec<u8>, String> {
        self.flush_surrogate()?;
        if self.length != self.limit {
            return Err("HTML request serialization size changed.".into());
        }
        self.bytes.ok_or("HTML request markup buffer is unavailable.".into())
    }
}

/// The name of an element in HTML markup.
#[derive(Clone, Copy)]
pub(in crate::scripting) struct TagName<'a> { prefix: Option<DomStringRef<'a>>, local: DomStringRef<'a> }

impl<'a> TagName<'a> {
    pub(in crate::scripting) const TEMPLATE: Self = Self { prefix: None, local: DomStringRef::Scalar("template") };

    /// The local name for HTML, SVG and MathML, and the qualified name for
    /// other namespaces.
    /// https://html.spec.whatwg.org/multipage/dynamic-markup-insertion.html#serialising-html-fragments
    pub(in crate::scripting) fn of(namespace: crate::html::Namespace, tag: &'a str, names: &'a [crate::html::ExpandedElementName]) -> Result<Self, String> {
        use crate::html::element_names;
        let local = element_names::local(namespace, tag, names)?;
        let by_local = namespace != crate::html::Namespace::Other
            || matches!(names.first().map(|name| &name.namespace), Some(element_names::ElementNamespaceValue::Other(uri)) if *uri == "http://www.w3.org/1998/Math/MathML");
        let prefix = if by_local { None } else { element_names::prefix(namespace, names)?.map(|prefix| prefix.view()) };
        Ok(Self { prefix, local })
    }
}

impl Markup {
    pub(in crate::scripting) fn new() -> Self { Self::Scalar(String::new()) }

    fn admit(state: &mut State, current: usize, extra: usize) -> Result<(), String> {
        if current.checked_add(extra).is_none_or(|n| n > state.limits.host.string_bytes) {
            return Err("HTML serialization exceeds the host string limit.".into());
        }
        state.copies(extra)
    }

    pub(in crate::scripting) fn push(&mut self, state: &mut State, text: &str) -> Result<(), String> {
        self.append(state, DomStringRef::Scalar(text))
    }

    pub(in crate::scripting) fn append(&mut self, state: &mut State, value: DomStringRef<'_>) -> Result<(), String> {
        if !matches!(self, Self::Request(_)) {
            return self.append_part(state, value);
        }
        match value {
            DomStringRef::Scalar(text) => {
                let mut start = 0;
                while start < text.len() {
                    poll(state)?;
                    let end = text.floor_char_boundary((start + SERIALIZATION_BATCH).min(text.len()));
                    self.append_part(state, DomStringRef::Scalar(&text[start..end]))?;
                    start = end;
                }
            }
            DomStringRef::Raw(units) => {
                for part in units.chunks(SERIALIZATION_BATCH / size_of::<u16>()) {
                    poll(state)?;
                    self.append_part(state, DomStringRef::Raw(part))?;
                }
            }
        }
        Ok(())
    }

    fn append_part(&mut self, state: &mut State, value: DomStringRef<'_>) -> Result<(), String> {
        if value.is_empty() { return Ok(()); }
        match (self, value) {
            (Self::Request(out), value) => out.append(state, value)?,
            (Self::Scalar(out), DomStringRef::Scalar(text)) => {
                Self::admit(state, out.len(), text.len())?;
                if text.len() > out.capacity() - out.len() { state.copies(out.len())?; }
                out.try_reserve(text.len()).map_err(|_| "Cannot reserve HTML serialization.")?;
                out.push_str(text);
            }
            (output @ Self::Scalar(_), DomStringRef::Raw(raw)) => {
                let Self::Scalar(prefix) = output else { unreachable!() };
                state.work(prefix.len())?;
                let count = prefix.encode_utf16().count().checked_add(raw.len()).ok_or("HTML serialization size overflow.")?;
                Self::admit(state, 0, count.checked_mul(2).ok_or("HTML serialization size overflow.")?)?;
                let mut units = Vec::new();
                units.try_reserve_exact(count).map_err(|_| "Cannot reserve HTML serialization units.")?;
                units.extend(prefix.encode_utf16());
                units.extend_from_slice(raw);
                *output = Self::Units(units);
            }
            (Self::Units(out), text) => {
                state.work(text.logical_bytes())?;
                let count = match text {
                    DomStringRef::Scalar(s) => s.encode_utf16().count(),
                    DomStringRef::Raw(u) => u.len(),
                };
                Self::admit(state, out.len() * 2, count.checked_mul(2).ok_or("HTML serialization size overflow.")?)?;
                if count > out.capacity() - out.len() { state.copies(out.len() * 2)?; }
                out.try_reserve(count).map_err(|_| "Cannot reserve HTML serialization units.")?;
                out.extend(text.code_units());
            }
        }
        Ok(())
    }

    pub(in crate::scripting) fn escaped(&mut self, state: &mut State, value: DomStringRef<'_>, attribute: bool, raw: bool) -> Result<(), String> {
        if raw { state.work(value.logical_bytes())?; return self.append(state, value); }
        self.replaced(state, value, |ch| match ch {
            38 => Some("&amp;"), 160 => Some("&nbsp;"), 60 => Some("&lt;"), 62 => Some("&gt;"),
            34 if attribute => Some("&quot;"), _ => None,
        })
    }

    /// Appends a value with a text in place of some of its characters.
    pub(in crate::scripting) fn replaced(&mut self, state: &mut State, value: DomStringRef<'_>, entity: impl Fn(u32) -> Option<&'static str>) -> Result<(), String> {
        state.work(value.logical_bytes())?;
        let polled = matches!(self, Self::Request(_));
        let mut start = 0;
        match value {
            DomStringRef::Scalar(s) => {
                for (count, (index, ch)) in s.char_indices().enumerate() {
                    if polled && count % SERIALIZATION_BATCH == 0 { poll(state)?; }
                    if let Some(replacement) = entity(ch as u32) {
                        self.push(state, &s[start..index])?;
                        self.push(state, replacement)?;
                        start = index + ch.len_utf8();
                    }
                }
                self.push(state, &s[start..])
            }
            DomStringRef::Raw(units) => {
                for (index, &unit) in units.iter().enumerate() {
                    if polled && index % (SERIALIZATION_BATCH / size_of::<u16>()) == 0 { poll(state)?; }
                    if let Some(replacement) = entity(u32::from(unit)) {
                        self.append(state, DomStringRef::Raw(&units[start..index]))?;
                        self.push(state, replacement)?;
                        start = index + 1;
                    }
                }
                self.append(state, DomStringRef::Raw(&units[start..]))
            }
        }
    }

    pub(in crate::scripting) fn finish(self, state: &mut State) -> Result<Value, String> {
        match self {
            Self::Scalar(text) => Ok(Value::String(text)),
            Self::Units(units) => {
                state.work(units.len())?;
                Value::from_host_string_units(units, state.limits.host.string_bytes, |bytes| state.copies(bytes))
            }
            Self::Request(_) => Err("Request markup cannot be returned as a DOMString.".into()),
        }
    }

    pub(in crate::scripting) fn wrapped(&mut self, state: &mut State, open: &str, data: &DomString, close: &str) -> Result<(), String> {
        self.push(state, open)?;
        self.append(state, data.view())?;
        self.push(state, close)
    }

    pub(in crate::scripting) fn processing_instruction(&mut self, state: &mut State, target: &str, data: &DomString) -> Result<(), String> {
        self.push(state, "<?")?;
        self.push(state, target)?;
        self.wrapped(state, " ", data, "?>")
    }

    pub(in crate::scripting) fn open_tag(&mut self, state: &mut State, name: TagName<'_>, attrs: &[crate::html::Attribute]) -> Result<(), String> {
        self.push(state, "<")?;
        self.tag_name(state, name)?;
        state.work(attrs.len())?;
        for attr in attrs {
            self.push(state, " ")?;
            let prefix = match attr.name.namespace_uri().and_then(|uri| uri.scalar().ok()) {
                Some("http://www.w3.org/XML/1998/namespace") => Some("xml:"),
                Some("http://www.w3.org/2000/xmlns/") if attr.name.local() != "xmlns" => Some("xmlns:"),
                Some("http://www.w3.org/2000/xmlns/") => Some(""),
                Some("http://www.w3.org/1999/xlink") => Some("xlink:"),
                _ => None,
            };
            if let Some(prefix) = prefix {
                self.push(state, prefix)?;
                self.append(state, attr.name.local().view())?;
            } else {
                self.append(state, attr.name.qualified.view())?;
            }
            self.push(state, "=\"")?;
            self.escaped(state, attr.value.view(), true, false)?;
            self.push(state, "\"")?;
        }
        self.push(state, ">")
    }

    pub(in crate::scripting) fn close_tag(&mut self, state: &mut State, name: TagName<'_>) -> Result<(), String> {
        self.push(state, "</")?;
        self.tag_name(state, name)?;
        self.push(state, ">")
    }

    fn tag_name(&mut self, state: &mut State, name: TagName<'_>) -> Result<(), String> {
        if let Some(prefix) = name.prefix {
            self.append(state, prefix)?;
            self.push(state, ":")?;
        }
        self.append(state, name.local)
    }
}
