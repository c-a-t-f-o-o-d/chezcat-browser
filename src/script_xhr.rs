//! Genuine XMLHttpRequest state and original document-owned request snapshots.
use super::*;
use crate::javascript::xhr_interface::{Call, Error, Notification, Progress, ResponseData, ResponseKind, SendBody};
use crate::script_request_core as core;
use crate::script_storage::Lease;
use std::collections::VecDeque;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};
#[path = "script_xhr_mime.rs"]
mod mime;
const BASE: u32 = 0x8e00_0000;
const UPLOAD: u32 = 0x8f00_0000;
pub(super) struct Received {
    pub response: core::Reply,
    pub text: String,
    pub received_bytes: u64,
    pub _storage: Lease,
}
pub(super) struct CachedResponse {
    value: Value,
    _storage: Lease,
}
pub(super) struct Record {
    pub owner: u32,
    pub generation: u64,
    pub ready: u8,
    pub sent: bool,
    pub url: Option<crate::url::HttpUrl>,
    fragment: Option<String>,
    pub outgoing: crate::http::ScriptRequest,
    pub timeout: u32,
    pub credentials: bool,
    pub response_type: String,
    pub mime: String,
    pub request: Option<Arc<core::Request>>,
    pub response: Option<Received>,
    pub cached_response: Option<CachedResponse>,
    pub response_failed: bool,
    pub upload_active: bool,
}
impl Record {
    fn document_response(&self) -> Option<&core::Reply> {
        let response = &self.response.as_ref()?.response;
        (self.ready == 4
            && self.outgoing.method != crate::http::ScriptMethod::Head
            && !matches!(response.head.status, 204 | 205 | 304))
            .then_some(response)
    }

    fn clear_response(&mut self) {
        self.response = None;
        self.cached_response = None;
        self.response_failed = false;
    }
}
pub(super) struct State {
    pub records: Vec<Record>,
    pub pending: VecDeque<Arc<core::Request>>,
    pub used: Arc<AtomicUsize>,
    pending_storage: Lease,
    /// Where the window finds its requests by number.
    pub transfers: Arc<core::Transfers>,
    /// The requests that the window has. A record that gave its own up
    /// takes no more news.
    asked: std::collections::BTreeMap<u64, std::sync::Weak<core::Request>>,
}
impl Default for State {
    fn default() -> Self {
        let used = Arc::new(AtomicUsize::new(0));
        Self {
            records: Vec::new(),
            pending: VecDeque::new(),
            used: used.clone(),
            pending_storage: Lease::empty(used),
            transfers: Arc::default(),
            asked: Default::default(),
        }
    }
}
fn exception(kind: &'static str, message: impl Into<String>) -> Error {
    Error::Exception(kind, message.into())
}
fn copy_text(text: &str) -> Result<String, String> {
    let mut next = String::new();
    next.try_reserve_exact(text.len())
        .map_err(|_| "Could not reserve request text.")?;
    next.push_str(text);
    Ok(next)
}
fn url_bytes(url: &crate::url::HttpUrl) -> usize {
    url.host.capacity() + url.path.capacity() + url.query.as_ref().map_or(0, String::capacity)
}
fn zero() -> Progress {
    Progress {
        length_computable: false,
        loaded: 0,
        total: 0,
    }
}
impl Bridge<'_> {
    pub(super) fn xhr_index(&self, object: u32) -> Option<(usize, bool)> {
        let (id, upload) = if (BASE..UPLOAD).contains(&object) {
            (object - BASE, false)
        } else if (UPLOAD..0x9000_0000).contains(&object) {
            (object - UPLOAD, true)
        } else {
            return None;
        };
        ((id as usize) < self.state.xhr.records.len()).then_some((id as usize, upload))
    }
    pub(super) fn xhr_owner(&self, object: u32) -> Option<u32> {
        self.xhr_index(object)
            .map(|(id, _)| self.state.xhr.records[id].owner)
    }
    pub(super) fn xhr_interface(&self, object: u32) -> Option<(u32, &'static str)> {
        self.xhr_index(object).map(|(id, upload)| {
            (
                self.state.xhr.records[id].owner,
                if upload {
                    "XMLHttpRequestUpload"
                } else {
                    "XMLHttpRequest"
                },
            )
        })
    }
    pub(super) fn xhr_handler_event<'a>(&self, object: u32, property: &'a str) -> Option<&'a str> {
        let (_, upload) = self.xhr_index(object)?;
        let event = property.strip_prefix("on")?;
        (matches!(
            event,
            "loadstart" | "progress" | "abort" | "error" | "load" | "timeout" | "loadend"
        ) || !upload && event == "readystatechange")
            .then_some(event)
    }
    pub(super) fn xhr_member(&self, object: u32, name: &str) -> bool {
        let Some((_, upload)) = self.xhr_index(object) else {
            return false;
        };
        script_element_properties::ordinary_interface_member(name)
            || matches!(
                name,
                "addEventListener" | "removeEventListener" | "dispatchEvent"
            )
            || self.xhr_handler_event(object, name).is_some()
            || !upload
                && matches!(
                    name,
                    "readyState"
                        | "timeout"
                        | "withCredentials"
                        | "upload"
                        | "responseURL"
                        | "status"
                        | "statusText"
                        | "responseType"
                        | "response"
                        | "responseText"
                        | "responseXML"
                        | "UNSENT"
                        | "OPENED"
                        | "HEADERS_RECEIVED"
                        | "LOADING"
                        | "DONE"
                        | "open"
                        | "send"
                        | "abort"
                        | "setRequestHeader"
                        | "getResponseHeader"
                        | "getAllResponseHeaders"
                        | "overrideMimeType"
                )
    }
    pub(super) fn xhr_response_data(&self, object: u32) -> Option<ResponseData<'_>> {
        let (id, upload) = self.xhr_index(object)?;
        if upload { return None; }
        let record = &self.state.xhr.records[id];
        let kind = match record.response_type.as_str() {
            "arraybuffer" => ResponseKind::ArrayBuffer,
            "blob" => ResponseKind::Blob,
            "json" => ResponseKind::Json,
            _ => return None,
        };
        if record.ready != 4 || record.response_failed {
            return Some(ResponseData::Empty);
        }
        if let Some(cached) = &record.cached_response {
            return Some(ResponseData::Cached(&cached.value));
        }
        if kind == ResponseKind::Json && record.response.is_none() {
            return Some(ResponseData::Empty);
        }
        Some(ResponseData::Bytes {
            owner: record.owner,
            kind,
            bytes: record.response.as_ref().map_or(&[], |received| received.response.body.as_slice()),
        })
    }

    fn xhr_response_header_value(&mut self, id: usize, name: &str) -> Result<Option<String>, String> {
        let Some(received) = self.state.xhr.records[id].response.as_ref() else {
            return Ok(None);
        };
        let headers = &received.response.head.headers;
        let scan = headers.iter().map(|(key, _)| key.len()).sum();
        let copied = headers.iter()
            .filter(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.len() + 2)
            .sum();
        self.state.work(scan)?;
        self.state.copies(copied)?;
        let mut value = String::new();
        value.try_reserve_exact(copied)
            .map_err(|_| "Could not reserve response header value.".to_string())?;
        let mut found = false;
        if let Some(received) = self.state.xhr.records[id].response.as_ref() {
            for (key, part) in &received.response.head.headers {
                if key.eq_ignore_ascii_case(name) {
                    if found {
                        value.push_str(", ");
                    }
                    value.push_str(part);
                    found = true;
                }
            }
        }
        Ok(found.then_some(value))
    }

    pub(super) fn xhr_blob_media_type(&mut self, object: u32, storage_room: usize) -> Result<String, String> {
        let (id, upload) = self.xhr_index(object).ok_or("Request response receiver is invalid.")?;
        let record = &self.state.xhr.records[id];
        if upload || record.ready != 4 || record.response_type != "blob" {
            return Err("Native request Blob response is unavailable.".into());
        }
        let require_room = |bytes| {
            if bytes > storage_room {
                Err("Native Blob response MIME storage allowance exhausted.".to_string())
            } else {
                Ok(())
            }
        };
        let override_bytes = record.mime.len();
        if override_bytes != 0 {
            require_room(override_bytes)?;
            self.state.copies(override_bytes)?;
            let source = &self.state.xhr.records[id].mime;
            let check = || {
                if self.state.execution_interrupt.as_ref().is_some_and(|signal| signal.is_cancelled()) {
                    Err("XHR Blob MIME copy was cancelled.".to_string())
                } else if self.state.execution_deadline.is_some_and(|deadline| Instant::now() >= deadline) {
                    Err("XHR Blob MIME copy time limit reached.".to_string())
                } else {
                    Ok(())
                }
            };
            check()?;
            let mut media_type = String::new();
            media_type.try_reserve_exact(override_bytes)
                .map_err(|_| "Could not reserve Blob MIME override.".to_string())?;
            require_room(media_type.capacity())?;
            let mut start = 0;
            while start < source.len() {
                check()?;
                let end = source.floor_char_boundary((start + 4096).min(source.len()));
                media_type.push_str(&source[start..end]);
                start = end;
            }
            return Ok(media_type);
        }
        if let Some(received) = record.response.as_ref() {
            let mut header_bytes: usize = 0;
            let mut parameter_slots: usize = 0;
            for (_, value) in received.response.head.headers.iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("Content-Type"))
            {
                header_bytes = header_bytes.saturating_add(value.len()).saturating_add(2);
                parameter_slots = parameter_slots.saturating_add(value.bytes().filter(|&b| b == b';').count());
            }
            // Include combined header storage as well as the parser's bounded
            // temporary strings and parameter table before constructing either.
            require_room(header_bytes.saturating_mul(9)
                .saturating_add(parameter_slots.saturating_mul(256)))?;
            if let Some(content_type) = self.xhr_response_header_value(id, "Content-Type")? {
                self.state.work(content_type.len())?;
                if let Some(parsed) = mime::extract_content_type(&content_type)? {
                    return parsed.serialize();
                }
            }
        }
        require_room("text/xml".len())?;
        copy_text("text/xml")
    }

    pub(super) fn xhr_cache_response(&mut self, object: u32, value: Option<Value>) -> Result<(), String> {
        let (id, upload) = self.xhr_index(object).ok_or("Request response receiver is invalid.")?;
        let record = &self.state.xhr.records[id];
        if upload || record.ready != 4 || !matches!(record.response_type.as_str(), "arraybuffer" | "blob" | "json")
            || record.cached_response.is_some() || record.response_failed
        {
            return Err("Native request response is not awaiting materialization.".into());
        }
        let Some(value) = value else {
            if record.response_type != "arraybuffer" {
                return Err("Only ArrayBuffer responses retain allocation failure.".into());
            }
            self.state.xhr.records[id].response_failed = true;
            return Ok(());
        };
        self.state.copies(value.bytes())?;
        let bytes = match &value {
            Value::String(text) => text.capacity(),
            Value::StringUnits(units) => units.capacity().checked_mul(2)
                .ok_or("Native JSON response storage overflow.")?,
            _ => 0,
        };
        let storage = Lease::new(self.state.xhr.used.clone(), bytes, self.state.limits.capacity.script_storage_bytes)?;
        self.state.xhr.records[id].cached_response = Some(CachedResponse { value, _storage: storage });
        Ok(())
    }

    fn xhr_html_document(&mut self, id: usize) -> Result<Value, String> {
        let record = &self.state.xhr.records[id];
        if let Some(cached) = &record.cached_response {
            return Ok(cached.value.clone());
        }
        let Some(response) = record.document_response() else {
            return Ok(Value::Null);
        };

        let response_mime = mime::parse(crate::http::response_content_type(&response.head.headers).unwrap_or(""))?;
        let override_mime = mime::parse(&record.mime)?;
        let final_mime = override_mime.as_ref().or(response_mime.as_ref());
        if final_mime.is_none_or(|mime| mime.essence != "text/html") {
            return Ok(Value::Null);
        }
        let charset = override_mime.as_ref().and_then(mime::Mime::charset)
            .or_else(|| response_mime.as_ref().and_then(mime::Mime::charset));
        let encoding = crate::loader::xhr_html_encoding(&response.body, charset);
        let bytes = response.body.len();
        let mut url = response.head.url.display();
        if let Some(fragment) = response.fragment.as_deref().or(record.fragment.as_deref()) {
            url.try_reserve_exact(1usize.checked_add(fragment.len()).ok_or("XHR URL size overflow.")?)
                .map_err(|_| "Cannot reserve the XHR Document URL.")?;
            url.push('#');
            url.push_str(fragment);
        }
        self.state.work(bytes.checked_mul(2).ok_or("XHR HTML decode work overflow.")?)?;
        self.state.copies(url.len())?;
        let limit = self.state.limits.capacity.script_storage_bytes;
        let used = self.state.xhr.used.clone();
        let text_limit = self.state.limits.host.string_bytes
            .min(limit.saturating_sub(used.load(Ordering::Acquire)));
        let deadline = self.state.execution_deadline;
        let interrupt = self.state.execution_interrupt.as_ref();
        let response = self.state.xhr.records[id].response.as_ref().unwrap();
        let markup = crate::text_codec::decode(&response.response.body, encoding, text_limit, &|| {
            if interrupt.is_some_and(|signal| signal.is_cancelled()) {
                Err("XHR HTML decode was cancelled.".into())
            } else if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
                Err("XHR HTML decode time limit reached.".into())
            } else {
                Ok(())
            }
        })?;
        let _markup_charge = Lease::new(used.clone(), markup.capacity(), limit)?;
        let value = self.parse_detached_html(&markup, url, encoding)?;
        self.state.xhr.records[id].cached_response = Some(CachedResponse {
            value: value.clone(),
            _storage: Lease::empty(used),
        });
        Ok(value)
    }

    pub(super) fn xhr_get(&mut self, object: u32, name: &str) -> Option<Result<Value, String>> {
        let (id, upload) = self.xhr_index(object)?;
        Some((|| {
            self.state.work(1)?;
            if self.xhr_handler_event(object, name).is_some() {
                return self
                    .handler(object, name)
                    .map(|value| value.unwrap_or(Value::Null));
            }
            if upload {
                return Ok(Value::Undefined);
            }
            let record = &self.state.xhr.records[id];
            let number = match name {
                "UNSENT" => Some(0),
                "OPENED" => Some(1),
                "HEADERS_RECEIVED" => Some(2),
                "LOADING" => Some(3),
                "DONE" => Some(4),
                "readyState" => Some(u32::from(record.ready)),
                "timeout" => Some(record.timeout),
                "status" => Some(
                    record
                        .response
                        .as_ref()
                        .filter(|_| record.ready >= 2)
                        .map_or(0, |received| u32::from(received.response.head.status)),
                ),
                _ => None,
            };
            if let Some(number) = number {
                return Ok(Value::Number(f64::from(number)));
            }
            if name == "withCredentials" {
                return Ok(Value::Bool(record.credentials));
            }
            if name == "upload" {
                return Ok(Value::Host(UPLOAD + id as u32));
            }
            if record.response_type == "document" && matches!(name, "response" | "responseXML") {
                return self.xhr_html_document(id);
            }
            if name == "responseXML" {
                return Ok(Value::Null);
            }
            if name == "response" && matches!(record.response_type.as_str(), "arraybuffer" | "blob" | "json") {
                let value = if record.ready == 4 && !record.response_failed {
                    record.cached_response.as_ref().map(|cached| &cached.value)
                } else { None };
                let bytes = value.map_or(0, Value::bytes);
                self.state.copies(bytes)?;
                return Ok(self.state.xhr.records[id].cached_response.as_ref()
                    .filter(|_| self.state.xhr.records[id].ready == 4 && !self.state.xhr.records[id].response_failed)
                    .map_or(Value::Null, |cached| cached.value.clone()));
            }
            if name == "responseURL" {
                let text = record
                    .response
                    .as_ref()
                    .filter(|_| record.ready >= 2)
                    .map(|received| received.response.head.url.display())
                    .unwrap_or_default();
                self.state.copies(text.len())?;
                return Ok(Value::String(text));
            }
            let text = match name {
                "responseType" => record.response_type.as_str(),
                "responseText" => record
                    .response
                    .as_ref()
                    .filter(|_| record.ready >= 3)
                    .map_or("", |received| received.text.as_str()),
                "response" => record
                    .response
                    .as_ref()
                    .filter(|_| record.ready >= 3)
                    .map_or("", |received| received.text.as_str()),
                "statusText" => record
                    .response
                    .as_ref()
                    .filter(|_| record.ready >= 2)
                    .map_or("", |received| received.response.head.status_text.as_str()),
                _ => return Ok(Value::Undefined),
            };
            let bytes = text.len();
            self.state.copies(bytes)?;
            let record = &self.state.xhr.records[id];
            let text = match name {
                "responseType" => record.response_type.as_str(),
                "responseText" => record
                    .response
                    .as_ref()
                    .filter(|_| record.ready >= 3)
                    .map_or("", |r| r.text.as_str()),
                "response" => record
                    .response
                    .as_ref()
                    .filter(|_| record.ready >= 3)
                    .map_or("", |r| r.text.as_str()),
                "statusText" => record
                    .response
                    .as_ref()
                    .filter(|_| record.ready >= 2)
                    .map_or("", |r| r.response.head.status_text.as_str()),
                _ => unreachable!(),
            };
            Ok(Value::String(copy_text(text)?))
        })())
    }
    pub(super) fn xhr_new(&mut self, owner: u32) -> Result<Value, String> {
        if self.event_target_count_refused(2) {
            return Err("XMLHttpRequest/EventTarget allowance exhausted.".into());
        }
        let id = u32::try_from(self.state.xhr.records.len())
            .ok()
            .filter(|id| *id < UPLOAD - BASE)
            .ok_or("XMLHttpRequest identity space exhausted.")?;
        let (replacement, added) = retained_storage::grow(
            &self.state.xhr.records,
            1,
            self.state
                .retained_limit
                .saturating_sub(self.state.retained),
        )?;
        self.state.work(1)?;
        if replacement.is_some() {
            self.state
                .copies(self.state.xhr.records.len() * std::mem::size_of::<Record>())?;
        }
        if let Some(mut next) = replacement {
            next.append(&mut self.state.xhr.records);
            self.state.xhr.records = next;
        }
        self.state.retained += added;
        self.state.xhr.records.push(Record {
            owner,
            generation: 0,
            ready: 0,
            sent: false,
            url: None,
            fragment: None,
            outgoing: crate::http::ScriptRequest {
                method: crate::http::ScriptMethod::Get,
                headers: Vec::new(),
                body: Vec::new(),
            },
            timeout: 0,
            credentials: false,
            response_type: String::new(),
            mime: String::new(),
            request: None,
            response: None,
            cached_response: None,
            response_failed: false,
            upload_active: false,
        });
        Ok(Value::Host(BASE + id))
    }
    pub(super) fn xhr_validate_member(
        &self,
        object: u32,
        name: &str,
    ) -> Result<(), (&'static str, String)> {
        let Some((id, upload)) = self.xhr_index(object) else {
            return Err((
                "TypeError",
                "XMLHttpRequest requires a genuine receiver.".into(),
            ));
        };
        if upload && self.xhr_handler_event(object, name).is_none() {
            return Err((
                "TypeError",
                "This operation requires XMLHttpRequest, not its upload target.".into(),
            ));
        }
        let record = &self.state.xhr.records[id];
        if name == "responseText" && !matches!(record.response_type.as_str(), "" | "text") {
            return Err((
                "InvalidStateError",
                "responseText requires the empty or text responseType.".into(),
            ));
        }
        if name == "responseXML" && !matches!(record.response_type.as_str(), "" | "document") {
            return Err((
                "InvalidStateError",
                "responseXML requires the empty or document responseType.".into(),
            ));
        }
        if (name == "responseXML" || name == "response" && record.response_type == "document")
            && record.document_response().is_some_and(|response| {
                let mime = if record.mime.is_empty() {
                    crate::http::response_content_type(&response.head.headers).unwrap_or("")
                } else {
                    &record.mime
                };
                let essence = mime.split(';')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase();
                matches!(essence.as_str(), "text/xml" | "application/xml") || essence.ends_with("+xml")
            })
        {
            return Err((
                "NotSupportedError",
                "XHR XML document parsing is not implemented.".into(),
            ));
        }
        Ok(())
    }
    pub(super) fn xhr_validate_set(
        &self,
        object: u32,
        name: &str,
        value: &Value,
    ) -> Result<(), (&'static str, String)> {
        self.xhr_validate_member(object, name)?;
        let (id, _) = self.xhr_index(object).unwrap();
        let record = &self.state.xhr.records[id];
        if self.xhr_handler_event(object, name).is_some() {
            return if matches!(value, Value::Function(_) | Value::Null | Value::Undefined) {
                Ok(())
            } else {
                Err((
                    "TypeError",
                    "Request handler attributes require a function or null.".into(),
                ))
            };
        }
        if name == "withCredentials" && (record.ready > 1 || record.sent) {
            return Err((
                "InvalidStateError",
                "withCredentials must be set before send.".into(),
            ));
        }
        if name == "responseType" {
            let Value::String(kind) = value else {
                return Err((
                    "TypeError",
                    "responseType requires a converted string.".into(),
                ));
            };
            if !matches!(
                kind.as_str(),
                "" | "text" | "json" | "document" | "arraybuffer" | "blob"
            ) {
                return Err((
                    "TypeError",
                    "Invalid XMLHttpRequestResponseType value.".into(),
                ));
            }
            if record.ready >= 3 {
                return Err((
                    "InvalidStateError",
                    "responseType cannot change during loading or after completion.".into(),
                ));
            }
            if !matches!(kind.as_str(), "" | "text" | "arraybuffer" | "blob" | "json" | "document") {
                return Err((
                    "NotSupportedError",
                    "This response type has no implemented request adapter yet.".into(),
                ));
            }
        }
        Ok(())
    }
    pub(super) fn xhr_set(
        &mut self,
        object: u32,
        name: &str,
        value: Value,
    ) -> Option<Result<(), String>> {
        let (id, _) = self.xhr_index(object)?;
        Some((|| {
            if self.xhr_handler_event(object, name).is_some() {
                return self.set_handler(object, name, value).map(|_| ());
            }
            match name {
                "timeout" => {
                    let timeout = timer_integer(&value)? as u32;
                    let record = &mut self.state.xhr.records[id];
                    record.timeout = timeout;
                    if let Some(request) = &record.request {
                        request.set_timeout(timeout);
                    }
                }
                "withCredentials" => self.state.xhr.records[id].credentials = value.truthy(),
                "responseType" => {
                    let Value::String(kind) = value else {
                        return Err("responseType requires converted text.".into());
                    };
                    let kind = copy_text(&kind)?;
                    let old = self.state.xhr.records[id].response_type.capacity();
                    self.state
                        .replace_storage(old, kind.capacity(), kind.len())?;
                    self.state.xhr.records[id].response_type = kind;
                }
                _ => return Err("This XMLHttpRequest property has no native setter.".into()),
            }
            Ok(())
        })())
    }
    fn xhr_event(
        &mut self,
        target: u32,
        name: &'static str,
        progress: Option<Progress>,
    ) -> Result<usize, String> {
        let owner = self
            .xhr_owner(target)
            .ok_or("Native request event target is invalid.")?;
        let args = [Value::String(name.into())];
        let value = if let Some(data) = progress {
            self.construct_progress_event(
                owner,
                &args,
                Some(&[
                    ("lengthComputable", Value::Bool(data.length_computable)),
                    ("loaded", Value::Number(data.loaded as f64)),
                    ("total", Value::Number(data.total as f64)),
                ]),
            )?
        } else {
            self.construct_base_event(owner, &args, None)?
        };
        let Value::Host(event) = value else {
            unreachable!()
        };
        let token = match self.begin_synthetic_dispatch(target, &[Value::Host(event)]) {
            Ok(token) => token,
            Err(error) => {
                self.rollback_base_event(event)?;
                return Err(error);
            }
        };
        let id = self.created_event_index(event).unwrap();
        self.state.created_events[id].trusted = true;
        Ok(token)
    }
    pub(super) fn xhr_notification(
        &mut self,
        notification: Notification,
    ) -> Result<Option<usize>, String> {
        let Some((id, _)) = self.xhr_index(notification.target) else {
            return Ok(None);
        };
        if self.state.xhr.records[id].generation != notification.generation {
            return Ok(None);
        }
        self.xhr_event(
            notification.target,
            notification.event,
            notification.progress,
        )
        .map(Some)
    }
    pub(super) fn xhr_finish_abort(&mut self, target: u32, generation: u64) {
        if let Some((id, _)) = self.xhr_index(target) {
            let record = &mut self.state.xhr.records[id];
            if record.generation == generation && record.ready == 4 {
                record.ready = 0;
            }
        }
    }
    pub(super) fn xhr_needs_body(&self, object: u32) -> Result<bool, Error> {
        let (id, upload) = self
            .xhr_index(object)
            .ok_or_else(|| exception("TypeError", "XMLHttpRequest requires a genuine receiver."))?;
        if upload {
            return Err(exception("TypeError", "Upload targets have no request operations."));
        }
        Self::send_accepts_body(&self.state.xhr.records[id])
    }

    pub(super) fn xhr_document_body(&mut self, document: u32, room: usize) -> Result<Vec<u8>, Error> {
        self.native_node_access(document)
            .map_err(|(name, message)| Error::Exception(name, message))?;
        if document != DOCUMENT || self.doc.kind != crate::html::DocumentKind::Html {
            return Err(exception("NotSupportedError", "Only the current HTML Document can be serialized for XHR."));
        }
        self.serialize_html_request(room).map_err(|message| {
            if matches!(message.as_str(),
                script_inner_html::REQUEST_TEMPLATE_UNAVAILABLE | script_inner_html::REQUEST_SVG_UNAVAILABLE)
            {
                Error::Exception("NotSupportedError", message)
            } else {
                message.into()
            }
        })
    }

    fn send_accepts_body(record: &Record) -> Result<bool, Error> {
        if record.ready != 1 || record.sent {
            return Err(exception("InvalidStateError", "send requires an opened, unsent request."));
        }
        if record.owner != WINDOW {
            return Err(exception("NotSupportedError", "Child-window XHR dispatch is not implemented."));
        }
        Ok(!matches!(
            record.outgoing.method,
            crate::http::ScriptMethod::Get | crate::http::ScriptMethod::Head
        ))
    }

    pub(super) fn xhr_call(
        &mut self,
        object: u32,
        method: &str,
        args: &[Value],
        body: Option<SendBody>,
    ) -> Result<Call, Error> {
        let (id, upload) = self
            .xhr_index(object)
            .ok_or_else(|| exception("TypeError", "XMLHttpRequest requires a genuine receiver."))?;
        if upload {
            return Err(exception(
                "TypeError",
                "Upload targets have no request operations.",
            ));
        }
        let operation = crate::javascript::xhr_interface::operation(method)
            .ok_or_else(|| exception("TypeError", "Unknown native request operation."))?;
        self.state.work(1)?;
        match operation {
            "open" => {
                let Some(Value::String(name)) = args.first() else {
                    return Err(exception("TypeError", "open requires a converted method."));
                };
                let method = crate::http::ScriptMethod::parse(name)
                    .map_err(|(kind, message)| exception(kind, message))?;
                let Some(Value::String(reference)) = args.get(1) else {
                    return Err(exception("TypeError", "open requires a converted URL."));
                };
                if args.get(2).is_some_and(|value| !value.truthy()) {
                    return Err(exception(
                        "NotSupportedError",
                        "Synchronous XHR is not implemented; use the asynchronous request path.",
                    ));
                }
                if args
                    .iter()
                    .skip(3)
                    .take(2)
                    .any(|value| !matches!(value, Value::Null | Value::Undefined))
                {
                    return Err(exception(
                        "NotSupportedError",
                        "Explicit XHR username/password authentication is not implemented.",
                    ));
                }
                let origin = self
                    .state
                    .location
                    .as_ref()
                    .map(|view| &view.source)
                    .ok_or_else(|| {
                        exception("InvalidStateError", "No document location is installed.")
                    })?;
                if origin.url.is_none() {
                    return Err(exception(
                        "NotSupportedError",
                        "Opaque/local document script networking is not implemented.",
                    ));
                }
                let target = crate::navigation::resolve(
                    reference,
                    self.state.dynamic.base.as_ref().unwrap_or(origin),
                )
                .map_err(|error| exception("SyntaxError", error))?;
                let fragment = target.fragment;
                let url = target.url.ok_or_else(|| {
                    exception("NotSupportedError", "XHR requires an HTTP or HTTPS URL.")
                })?;
                let generation = self.state.xhr.records[id]
                    .generation
                    .checked_add(1)
                    .ok_or_else(|| {
                        exception(
                            "QuotaExceededError",
                            "Request generation identity space exhausted.",
                        )
                    })?;
                let old = self.state.xhr.records[id].url.as_ref().map_or(0, url_bytes)
                    + self.state.xhr.records[id].fragment.as_ref().map_or(0, String::capacity)
                    + self.state.xhr.records[id].outgoing.payload_bytes();
                let new = url_bytes(&url) + fragment.as_ref().map_or(0, String::capacity);
                self.state.copies(new)?;
                let retained = self
                    .state
                    .retained
                    .checked_sub(old)
                    .and_then(|bytes| bytes.checked_add(new))
                    .filter(|bytes| *bytes <= self.state.retained_limit)
                    .ok_or_else(|| Error::Fatal("XHR URL storage allowance exhausted.".into()))?;
                let fire = self.state.xhr.records[id].ready != 1;
                self.state.retained = retained;
                let token = if fire {
                    match self.xhr_event(object, "readystatechange", None) {
                        Ok(token) => Some(token),
                        Err(error) => {
                            self.state.retained = self.state.retained - new + old;
                            return Err(error.into());
                        }
                    }
                } else {
                    None
                };
                let record = &mut self.state.xhr.records[id];
                if let Some(request) = record.request.take() {
                    request.abort();
                }
                record.clear_response();
                record.url = Some(url);
                record.fragment = fragment;
                record.outgoing = crate::http::ScriptRequest {
                    method,
                    headers: Vec::new(),
                    body: Vec::new(),
                };
                record.generation = generation;
                record.ready = 1;
                record.sent = false;
                record.upload_active = false;
                let mut call = Call::value(Value::Undefined);
                if fire {
                    call.notifications[0] = Some(Notification {
                        target: object,
                        generation,
                        event: "readystatechange",
                        progress: None,
                    });
                }
                call.initial_token = token;
                Ok(call)
            }
            "setRequestHeader" => {
                let record = &self.state.xhr.records[id];
                if record.ready != 1 || record.sent {
                    return Err(exception(
                        "InvalidStateError",
                        "Request headers require an opened, unsent request.",
                    ));
                }
                let (Some(Value::String(name)), Some(Value::String(value))) =
                    (args.first(), args.get(1))
                else {
                    return Err(exception(
                        "TypeError",
                        "setRequestHeader requires converted ByteStrings.",
                    ));
                };
                let value = value.trim_matches([' ', '\t']);
                if !crate::http::script_request::token(name)
                    || value.bytes().any(|byte| matches!(byte, 0 | b'\r' | b'\n'))
                {
                    return Err(exception(
                        "SyntaxError",
                        "Invalid HTTP request header name/value.",
                    ));
                }
                if crate::http::script_request::forbidden_header(name) {
                    return Ok(Call::value(Value::Undefined));
                }
                if !value.is_ascii() {
                    return Err(exception(
                        "NotSupportedError",
                        "Non-ASCII request header wire values are not implemented.",
                    ));
                }
                crate::http::script_request::validate_header(name, value)
                    .map_err(|message| exception("SyntaxError", message))?;
                let old = record.outgoing.payload_bytes();
                let mut next = record.outgoing.try_copy()?;
                if let Some((_, previous)) = next
                    .headers
                    .iter_mut()
                    .find(|(key, _)| key.eq_ignore_ascii_case(name))
                {
                    previous
                        .try_reserve(2 + value.len())
                        .map_err(|_| "Could not combine request headers.".to_string())?;
                    previous.push_str(", ");
                    previous.push_str(value);
                } else {
                    next.headers
                        .try_reserve(1)
                        .map_err(|_| "Could not reserve request header entry.".to_string())?;
                    next.headers.push((copy_text(name)?, copy_text(value)?));
                }
                let bytes = next.payload_bytes();
                self.state.replace_storage(old, bytes, bytes)?;
                self.state.xhr.records[id].outgoing = next;
                Ok(Call::value(Value::Undefined))
            }
            "send" => {
                let record = &self.state.xhr.records[id];
                let accepts_body = Self::send_accepts_body(record)?;
                let origin = self
                    .state
                    .origin
                    .as_ref()
                    .filter(|_| self.state.location.as_ref().is_some_and(|view| view.source.url.is_some()))
                    .ok_or_else(|| {
                        exception("NotSupportedError", "XHR requires a web document origin.")
                    })?;
                let mut outgoing = record.outgoing.try_copy()?;
                let has_body = accepts_body
                    && (body.is_some()
                        || args.first().is_some_and(|value| {
                            !matches!(value, Value::Null | Value::Undefined)
                        }));
                let mut force_utf8 = false;
                if has_body {
                    let (bytes, content_type, rewrite_charset) = match body {
                        Some(SendBody {
                            bytes,
                            content_type,
                            force_utf8,
                        }) => (bytes, content_type, force_utf8),
                        None => match args.first() {
                            Some(Value::String(text)) => {
                                let mut bytes = Vec::new();
                                bytes.try_reserve_exact(text.len())
                                    .map_err(|_| "Could not reserve request body.".to_string())?;
                                bytes.extend_from_slice(text.as_bytes());
                                (bytes, Some(std::borrow::Cow::Borrowed("text/plain;charset=UTF-8")), true)
                            }
                            _ => {
                                return Err(exception(
                                    "NotSupportedError",
                                    "This request body has no implemented adapter.",
                                ))
                            }
                        },
                    };
                    outgoing.body = bytes;
                    let has_content_type = outgoing.headers.iter()
                        .any(|(name, _)| name.eq_ignore_ascii_case("content-type"));
                    force_utf8 = rewrite_charset && has_content_type;
                    if let Some(content_type) = content_type.filter(|_| !has_content_type) {
                        outgoing.headers.try_reserve(1)
                            .map_err(|_| "Could not reserve body content type.".to_string())?;
                        outgoing.headers.push(("Content-Type".into(), content_type.into_owned()));
                    }
                }
                let policy = self.state.dynamic.policy.clone();
                let target = record
                    .url
                    .as_ref()
                    .ok_or_else(|| {
                        exception("InvalidStateError", "Opened request URL is missing.")
                    })?
                    .clone();
                let origin = origin.clone();
                let generation = record.generation;
                let timeout = record.timeout;
                let credentials = if record.credentials {
                    crate::http::ScriptCredentials::Include
                } else {
                    crate::http::ScriptCredentials::SameOrigin
                };
                if force_utf8 {
                    if let Some((_, value)) = outgoing
                        .headers
                        .iter_mut()
                        .find(|(name, _)| name.eq_ignore_ascii_case("content-type"))
                    {
                        self.state.work(value.len())?;
                        if let Some(mut parsed) = mime::parse(value)? {
                            if parsed.force_utf8() {
                                *value = parsed.serialize()?;
                            }
                        }
                    }
                }
                let copied = outgoing.payload_bytes()
                    + policy.owned_bytes()
                    + url_bytes(&target)
                    + origin.bytes();
                self.state.copies(copied)?;
                let limit = self.state.limits.capacity.script_storage_bytes;
                let mut request = core::Request::prepare(
                    core::Id {
                        receiver: object,
                        generation,
                    },
                    target,
                    origin,
                    outgoing,
                    credentials,
                    policy,
                    timeout,
                    self.state.limits.host.string_bytes.min(limit),
                    self.state.xhr.used.clone(),
                    limit,
                )?;
                let upload_listeners = self
                    .state
                    .listeners
                    .iter()
                    .any(|listener| listener.target == UPLOAD + id as u32);
                let settings = Arc::get_mut(&mut request).unwrap();
                settings.force_preflight = upload_listeners;
                settings.observe_upload = has_body && upload_listeners;
                let growth = self.prepare_script_request_queue()?;
                let token = self.xhr_event(object, "loadstart", Some(zero()))?;
                self.enqueue_script_request(request.clone(), growth);
                let record = &mut self.state.xhr.records[id];
                record.sent = true;
                record.request = Some(request);
                record.upload_active = has_body && upload_listeners;
                let mut call = Call::value(Value::Undefined);
                call.notifications[0] = Some(Notification {
                    target: object,
                    generation,
                    event: "loadstart",
                    progress: Some(zero()),
                });
                call.initial_token = Some(token);
                if has_body && upload_listeners {
                    call.notifications[1] = Some(Notification {
                        target: UPLOAD + id as u32,
                        generation,
                        event: "loadstart",
                        progress: Some(Progress {
                            length_computable: record.request.as_ref().unwrap().outgoing.body.len()
                                != 0,
                            loaded: 0,
                            total: record.request.as_ref().unwrap().outgoing.body.len() as u64,
                        }),
                    });
                }
                Ok(call)
            }
            "abort" => {
                let record = &self.state.xhr.records[id];
                let active = record.sent && matches!(record.ready, 1..=3);
                if !active {
                    let record = &mut self.state.xhr.records[id];
                    if record.ready == 4 {
                        record.ready = 0;
                        record.clear_response();
                    }
                    return Ok(Call::value(Value::Undefined));
                }
                let generation = record.generation.checked_add(1).ok_or_else(|| {
                    exception(
                        "QuotaExceededError",
                        "Request generation identity space exhausted.",
                    )
                })?;
                let upload = record.upload_active;
                let token = self.xhr_event(object, "readystatechange", None)?;
                let record = &mut self.state.xhr.records[id];
                if let Some(request) = record.request.take() {
                    request.abort();
                }
                record.clear_response();
                record.sent = false;
                record.ready = 4;
                record.generation = generation;
                record.upload_active = false;
                let mut call = Call::value(Value::Undefined);
                call.initial_token = Some(token);
                call.finish = Some((object, generation));
                call.notifications[0] = Some(Notification {
                    target: object,
                    generation,
                    event: "readystatechange",
                    progress: None,
                });
                let mut at = 1;
                if upload {
                    for event in ["abort", "loadend"] {
                        call.notifications[at] = Some(Notification {
                            target: UPLOAD + id as u32,
                            generation,
                            event,
                            progress: Some(zero()),
                        });
                        at += 1;
                    }
                }
                for event in ["abort", "loadend"] {
                    call.notifications[at] = Some(Notification {
                        target: object,
                        generation,
                        event,
                        progress: Some(zero()),
                    });
                    at += 1;
                }
                Ok(call)
            }
            "getResponseHeader" | "getAllResponseHeaders" => {
                let record = &self.state.xhr.records[id];
                let Some(received) = record.response.as_ref().filter(|_| record.ready >= 2) else {
                    return Ok(Call::value(if operation == "getResponseHeader" {
                        Value::Null
                    } else {
                        Value::String(String::new())
                    }));
                };
                self.state.work(received.response.head.headers.len())?;
                if operation == "getResponseHeader" {
                    let Some(Value::String(name)) = args.first() else {
                        return Err(exception(
                            "TypeError",
                            "getResponseHeader requires a converted ByteString.",
                        ));
                    };
                    self.state.work(name.len())?;
                    if !crate::http::script_request::token(name) {
                        return Ok(Call::value(Value::Null));
                    }
                    let value = self.xhr_response_header_value(id, name)?;
                    return Ok(Call::value(value.map_or(Value::Null, Value::String)));
                }
                let copied: usize = self.state.xhr.records[id]
                    .response
                    .as_ref()
                    .unwrap()
                    .response
                    .head
                    .headers
                    .iter()
                    .map(|(name, value)| name.len() + value.len() + 4)
                    .sum();
                self.state.copies(
                    copied.checked_mul(3).ok_or_else(|| {
                        Error::Fatal("Response header copy work overflow.".into())
                    })?,
                )?;
                let mut values = std::collections::BTreeMap::<String, String>::new();
                for (name, value) in &self.state.xhr.records[id]
                    .response
                    .as_ref()
                    .unwrap()
                    .response
                    .head
                    .headers
                {
                    if let Some(previous) = values.get_mut(name) {
                        previous
                            .try_reserve(2 + value.len())
                            .map_err(|_| "Could not combine response header values.".to_string())?;
                        previous.push_str(", ");
                        previous.push_str(value);
                    } else {
                        values.insert(copy_text(name)?, copy_text(value)?);
                    }
                }
                let result = if operation == "getResponseHeader" {
                    let Some(Value::String(name)) = args.first() else {
                        return Err(exception(
                            "TypeError",
                            "getResponseHeader requires a converted ByteString.",
                        ));
                    };
                    if !crate::http::script_request::token(name) {
                        Value::Null
                    } else {
                        values
                            .remove(&name.to_ascii_lowercase())
                            .map_or(Value::Null, Value::String)
                    }
                } else {
                    let size = values
                        .iter()
                        .map(|(name, value)| name.len() + value.len() + 4)
                        .sum();
                    let mut text = String::new();
                    text.try_reserve_exact(size)
                        .map_err(|_| "Could not reserve response header text.".to_string())?;
                    for (name, value) in values {
                        text.push_str(&name);
                        text.push_str(": ");
                        text.push_str(&value);
                        text.push_str("\r\n");
                    }
                    Value::String(text)
                };
                self.state.copies(result.bytes())?;
                Ok(Call::value(result))
            }
            "overrideMimeType" => {
                if self.state.xhr.records[id].ready >= 3 {
                    return Err(exception(
                        "InvalidStateError",
                        "MIME override cannot change during loading or after completion.",
                    ));
                }
                let Some(Value::String(mime)) = args.first() else {
                    return Err(exception(
                        "TypeError",
                        "overrideMimeType requires converted text.",
                    ));
                };
                self.state.work(mime.len())?;
                let mime = match mime::parse(mime)? {
                    Some(mime) => mime.serialize()?,
                    None => "application/octet-stream".into(),
                };
                let old = self.state.xhr.records[id].mime.capacity();
                self.state
                    .replace_storage(old, mime.capacity(), mime.len())?;
                self.state.xhr.records[id].mime = mime;
                Ok(Call::value(Value::Undefined))
            }
            _ => Err(exception("TypeError", "Unknown XMLHttpRequest operation.")),
        }
    }
    pub(super) fn prepare_script_request_queue(
        &mut self,
    ) -> Result<Option<(VecDeque<Arc<core::Request>>, Lease)>, String> {
        let before = self.state.xhr.pending.capacity();
        if self.state.xhr.pending.len() < before {
            return Ok(None);
        }
        let limit = self.state.limits.capacity.script_storage_bytes;
        let available = limit.saturating_sub(self.state.xhr.used.load(Ordering::Acquire));
        let slot = std::mem::size_of::<Arc<core::Request>>();
        let growth = before.max(4).min(available / slot);
        let capacity = before
            .checked_add(growth)
            .filter(|_| growth > 0)
            .ok_or("Pending script request backing exhausted.")?;
        let mut next = VecDeque::new();
        next.try_reserve_exact(capacity)
            .map_err(|_| "Could not reserve pending script requests.")?;
        let bytes = next
            .capacity()
            .checked_sub(before)
            .and_then(|slots| slots.checked_mul(slot))
            .ok_or("Pending script request storage overflow.")?;
        let storage = Lease::new(self.state.xhr.used.clone(), bytes, limit)?;
        self.state.copies(self.state.xhr.pending.len() * slot)?;
        Ok(Some((next, storage)))
    }

    pub(super) fn enqueue_script_request(
        &mut self,
        request: Arc<core::Request>,
        growth: Option<(VecDeque<Arc<core::Request>>, Lease)>,
    ) {
        if let Some((mut next, storage)) = growth {
            next.append(&mut self.state.xhr.pending);
            self.state.xhr.pending = next;
            self.state.xhr.pending_storage.merge(storage);
        }
        self.state.xhr.pending.push_back(request);
    }
    pub(super) fn xhr_cancel_all(&mut self) {
        self.state.xhr.cancel();
    }
}

impl State {
    pub(super) fn cancel(&mut self) {
        for record in &mut self.records {
            if let Some(request) = record.request.take() {
                request.abort();
            }
            record.sent = false;
            record.ready = 0;
            record.clear_response();
            record.upload_active = false;
            record.generation = record.generation.saturating_add(1);
        }
        self.pending.clear();
    }

    /// Cancel the requests on their way without an event. What has arrived
    /// stays.
    pub(super) fn stop(&mut self) {
        for record in &mut self.records {
            let Some(request) = record.request.take() else { continue };
            request.abort();
            (record.sent, record.upload_active) = (false, false);
            record.generation = record.generation.saturating_add(1);
        }
        self.pending.clear();
    }
}
fn response_encoding(runtime: &mut Runtime, record: &Record, response: &core::Reply) -> Result<&'static str, String> {
    let response_mime = mime::parse(crate::http::response_content_type(&response.head.headers).unwrap_or(""))?;
    let override_mime = mime::parse(&record.mime)?;
    // Charset selection is separate from the final MIME type: an override
    // without a charset preserves the response's charset parameter.
    let label = override_mime
        .as_ref()
        .and_then(|mime| mime.charset())
        .or_else(|| response_mime.as_ref().and_then(|mime| mime.charset()));
    if let Some(encoding) = label.and_then(Runtime::request_text_encoding_label) {
        return Ok(encoding);
    }
    let final_mime = override_mime.as_ref().or(response_mime.as_ref())
        .map_or("text/xml", |mime| mime.essence.as_str());
    let xml = final_mime == "text/xml" || final_mime == "application/xml" || final_mime.ends_with("+xml");
    if record.response_type.is_empty() && xml {
        return Ok(runtime.xml_request_text_encoding(&response.body)?.unwrap_or("utf-8"));
    }
    Ok("utf-8")
}

impl Page {
    pub(crate) fn has_native_script_requests(&self) -> bool {
        self.state.fetch.is_pending() || self.state.xhr.records.iter().any(|record| record.sent)
    }
    pub(crate) fn native_request_pending_count(&self) -> usize {
        self.state.xhr.pending.len()
    }
    pub(crate) fn take_native_request(&mut self) -> Option<Arc<core::Request>> {
        let request = self.state.xhr.pending.pop_front()?;
        // The networking handoff follows the scripted loadstart callbacks.
        request.timeout.start();
        Some(request)
    }
    /// The next request for the window. One that was aborted before stays here.
    pub(crate) fn take_transfer_order(&mut self) -> Option<core::TransferOrder> {
        loop {
            let request = self.take_native_request()?;
            if request.cancel.load(Ordering::Acquire) { continue; }
            let xhr = &mut self.state.xhr;
            let order = request.order(&xhr.transfers, self.state.limits.capacity.script_storage_bytes);
            xhr.asked.retain(|_, request| request.strong_count() != 0);
            xhr.asked.insert(order.number, Arc::downgrade(&request));
            return Some(order);
        }
    }

    /// Let the page and its window share the numbers of the page thread.
    pub(crate) fn connect_transfers(&mut self, transfers: &Arc<core::Transfers>) {
        self.state.xhr.transfers = transfers.clone();
    }

    pub(crate) fn transfers(&self) -> Arc<core::Transfers> {
        self.state.xhr.transfers.clone()
    }

    pub(crate) fn complete_transfer(
        &mut self, doc: &mut Document, forms: &mut Forms, news: core::TransferNews,
    ) -> Outcome {
        let Some(request) = self.state.xhr.asked.get(&news.number).and_then(std::sync::Weak::upgrade) else {
            return Outcome::default();
        };
        let (used, limit) = self.native_request_storage();
        let Some(delivery) = request.receive(news.news, &used, limit) else { return Outcome::default() };
        if matches!(delivery, core::Delivery::Finished(..)) { self.state.xhr.asked.remove(&news.number); }
        self.complete_native_request(doc, forms, core::Completion { epoch: 0, request, delivery })
    }

    pub(crate) fn native_request_storage(&self) -> (Arc<AtomicUsize>, usize) {
        (
            self.state.xhr.used.clone(),
            self.state.limits.capacity.script_storage_bytes,
        )
    }
    fn current_xhr_request(&self, request: &Arc<core::Request>) -> Option<usize> {
        let id = request.id.receiver.checked_sub(BASE)? as usize;
        let record = self.state.xhr.records.get(id)?;
        (record.sent
            && record.generation == request.id.generation
            && record
                .request
                .as_ref()
                .is_some_and(|current| Arc::ptr_eq(current, request))
            && !request.cancel.load(Ordering::Acquire))
        .then_some(id)
    }
    fn dispatch_request_notification(
        &mut self,
        doc: &mut Document,
        forms: &mut Forms,
        notification: Notification,
    ) -> bool {
        let token = match (Bridge {
            doc,
            forms,
            state: &mut self.state,
        })
        .xhr_notification(notification)
        {
            Ok(Some(token)) => token,
            Ok(None) => return true,
            Err(error) => {
                self.state.error("XHR event admission", &error);
                return false;
            }
        };
        let result = self.runtime.invoke_native_dispatch(
            token,
            &mut Bridge {
                doc,
                forms,
                state: &mut self.state,
            },
        );
        if let Err(error) = result {
            self.state.error("XHR event delivery", &error);
            (Bridge {
                doc,
                forms,
                state: &mut self.state,
            })
            .xhr_cancel_all();
            return false;
        }
        if !self.microtask_checkpoint(doc, forms) {
            (Bridge {
                doc,
                forms,
                state: &mut self.state,
            })
            .xhr_cancel_all();
            return false;
        }
        true
    }
    fn decode_xhr_response(&mut self, id: usize, storage_limit: usize) -> Result<(), core::Failure> {
        let record = &self.state.xhr.records[id];
        if matches!(record.response_type.as_str(), "arraybuffer" | "blob" | "json" | "document") {
            return Ok(());
        }
        let received = record.response.as_ref().ok_or(core::Failure::Storage)?;
        let label = response_encoding(&mut self.runtime, record, &received.response)
            .map_err(core::Failure::Network)?;
        let text = self.runtime.decode_request_text(&received.response.body, label)
            .map_err(core::Failure::Network)?;
        if text.len() > self.state.limits.host.string_bytes {
            return Err(core::Failure::Storage);
        }
        let received = self.state.xhr.records[id].response.as_mut().ok_or(core::Failure::Storage)?;
        received._storage.replace(received.response.body.capacity(), text.capacity(),
            storage_limit).map_err(core::Failure::Network)?;
        received.response.body = Vec::new();
        received.text = text;
        Ok(())
    }

    fn xhr_completion_failure(&mut self, id: usize, error: core::Failure) -> &'static str {
        let event = if matches!(error, core::Failure::Timeout) { "timeout" } else { "error" };
        match error {
            core::Failure::Network(message) => self.state.log(&format!("XHR request failed: {message}")),
            core::Failure::Storage => self.state.error("XHR completion", "Native request response storage was refused."),
            core::Failure::Timeout => {}
        }
        self.state.xhr.records[id].clear_response();
        event
    }

    pub(crate) fn complete_native_request(
        &mut self,
        doc: &mut Document,
        forms: &mut Forms,
        completion: core::Completion,
    ) -> Outcome {
        if completion.request.consumer == core::Consumer::Fetch {
            return self.complete_window_fetch(doc, forms, completion);
        }
        let before = self.state.errors;
        let Some(id) = self.current_xhr_request(&completion.request) else {
            return Outcome::default();
        };
        if !self.state.enabled || !doc.scripting_enabled {
            return Outcome::default();
        }
        let generation = completion.request.id.generation;
        let target = completion.request.id.receiver;
        let (headers_only, partial, result, storage) = match completion.delivery {
            core::Delivery::UploadSent => {
                if !self.state.xhr.records[id].upload_active {
                    return Outcome::default();
                }
                self.begin_job();
                self.state.xhr.records[id].upload_active = false;
                let count = completion.request.outgoing.body.len() as u64;
                let progress = Progress { length_computable: count != 0, loaded: count, total: count };
                for event in ["progress", "load", "loadend"] {
                    if self.current_xhr_request(&completion.request).is_none()
                        || !self.dispatch_request_notification(
                            doc, forms, Notification {
                                target: UPLOAD + id as u32, generation, event, progress: Some(progress),
                            },
                        )
                    {
                        break;
                    }
                }
                return Outcome {
                    layout_changed: std::mem::take(&mut self.state.changed),
                    errors: self.state.errors.saturating_sub(before),
                    ..Outcome::default()
                };
            }
            core::Delivery::Headers(reply, storage) => (true, false, Ok(reply), Some(storage)),
            core::Delivery::Body(reply, storage) => (false, true, Ok(reply), Some(storage)),
            core::Delivery::Finished(result, storage) => (false, false, result, storage),
        };
        let previous_ready = self.state.xhr.records[id].ready;
        let previous_loaded = self.state.xhr.records[id].response.as_ref()
            .map_or(0, |response| response.received_bytes);
        if (headers_only && previous_ready >= 2)
            || (partial && (previous_ready < 2
                || result.as_ref().is_ok_and(|reply| reply.body.len() as u64 <= previous_loaded)))
        {
            return Outcome::default();
        }
        self.begin_job();
        let result = match result {
            Ok(response) => {
                if !headers_only && !partial {
                    self.state.log(&format!(
                        "XHR native response: status {}; {} encoded body bytes, {} decoded body bytes.",
                        response.head.status, response.encoded_body_bytes, response.body.len()
                    ));
                }
                match storage {
                    Some(storage) => Ok(Received {
                        received_bytes: response.body.len() as u64,
                        response,
                        text: String::new(),
                        _storage: storage,
                    }),
                    None => Err(core::Failure::Storage),
                }
            }
            Err(error) => Err(error),
        };
        let terminal = match result {
            Ok(received) => {
                let loaded = received.received_bytes;
                let total = if completion.request.outgoing.method == crate::http::ScriptMethod::Head
                {
                    0
                } else {
                    received
                        .response
                        .head
                        .header("content-length")
                        .and_then(|value| value.parse::<u64>().ok())
                        .unwrap_or(0)
                };
                let progress = Progress {
                    length_computable: total != 0,
                    loaded,
                    total,
                };
                let previous = self.state.xhr.records[id].response.replace(received);
                let limit = self.state.limits.capacity.script_storage_bytes;
                if partial && self.decode_xhr_response(id, limit).is_err() {
                    // A partial snapshot must not replace prior visible data or
                    // fail the request if decoding or its storage was refused.
                    self.state.xhr.records[id].response = previous;
                    return Outcome::default();
                }
                drop(previous);
                let mut decode_failure = None;
                let first = if previous_ready >= 2 { 3 } else { 2 };
                let last = if headers_only { 2 } else { 3 };
                for ready in first..=last {
                    if self.current_xhr_request(&completion.request).is_none() {
                        break;
                    }
                    if ready == 3 {
                        // HEADERS_RECEIVED callbacks and their microtasks may
                        // select the MIME/response type, abort or reopen. Only
                        // the still-current request can decode its raw body.
                        if !partial {
                            if let Err(error) = self.decode_xhr_response(id, limit) {
                                decode_failure = Some(error);
                                break;
                            }
                        }
                        if loaded == 0 || (previous_ready == 3 && loaded == previous_loaded) {
                            continue;
                        }
                    }
                    self.state.xhr.records[id].ready = ready;
                    if !self.dispatch_request_notification(
                        doc,
                        forms,
                        Notification {
                            target,
                            generation,
                            event: "readystatechange",
                            progress: None,
                        },
                    ) {
                        break;
                    }
                }
                if headers_only {
                    None
                } else if let Some(error) = decode_failure {
                    Some((self.xhr_completion_failure(id, error), zero()))
                } else {
                    if self.current_xhr_request(&completion.request).is_some() {
                        self.dispatch_request_notification(
                            doc,
                            forms,
                            Notification {
                                target,
                                generation,
                                event: "progress",
                                progress: Some(progress),
                            },
                        );
                    }
                    if !partial && self.current_xhr_request(&completion.request).is_some() {
                        Some(("load", progress))
                    } else {
                        None
                    }
                }
            }
            Err(_) if partial => None,
            Err(error) => Some((self.xhr_completion_failure(id, error), zero())),
        };
        if let Some((event, progress)) = terminal {
            if self.current_xhr_request(&completion.request).is_some() {
                self.state.xhr.records[id].ready = 4;
                self.state.xhr.records[id].sent = false;
                self.state.xhr.records[id].request = None;
                if self.dispatch_request_notification(
                    doc,
                    forms,
                    Notification {
                        target,
                        generation,
                        event: "readystatechange",
                        progress: None,
                    },
                ) && self.state.xhr.records[id].generation == generation
                {
                    let upload = self.state.xhr.records[id].upload_active;
                    self.state.xhr.records[id].upload_active = false;
                    if upload {
                        for kind in [event, "loadend"] {
                            if self.state.xhr.records[id].generation != generation {
                                break;
                            }
                            if !self.dispatch_request_notification(
                                doc,
                                forms,
                                Notification {
                                    target: UPLOAD + id as u32,
                                    generation,
                                    event: kind,
                                    progress: Some(progress),
                                },
                            ) {
                                break;
                            }
                        }
                    }
                    for kind in [event, "loadend"] {
                        if self.state.xhr.records[id].generation != generation {
                            break;
                        }
                        if !self.dispatch_request_notification(
                            doc,
                            forms,
                            Notification {
                                target,
                                generation,
                                event: kind,
                                progress: Some(progress),
                            },
                        ) {
                            break;
                        }
                    }
                }
            }
        }
        Outcome {
            layout_changed: std::mem::take(&mut self.state.changed),
            errors: self.state.errors.saturating_sub(before),
            ..Outcome::default()
        }
    }
}
