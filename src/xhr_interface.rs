//! Canonical request interface objects and synchronous native notification seam.
use super::{Declaration, Fault, Function, Host, Ordinary, Runtime, Value};
pub(crate) const CALL_PREFIX: &str = "\0XHR.call.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ResponseKind {
    ArrayBuffer,
    Blob,
    Json,
}
/// A borrowed native response never crosses into a worker or copies its bytes
/// merely to inspect state. The runtime alone creates JavaScript identities.
pub(crate) enum ResponseData<'a> {
    Empty,
    Cached(&'a Value),
    Bytes {
        owner: u32,
        kind: ResponseKind,
        bytes: &'a [u8],
    },
}
#[derive(Clone, Copy)]
pub struct Progress {
    pub length_computable: bool,
    pub loaded: u64,
    pub total: u64,
}
#[derive(Clone, Copy)]
pub struct Notification {
    pub target: u32,
    pub generation: u64,
    pub event: &'static str,
    pub progress: Option<Progress>,
}
pub struct SendBody {
    pub(crate) bytes: Vec<u8>,
    pub(crate) content_type: Option<std::borrow::Cow<'static, str>>,
    pub(crate) force_utf8: bool,
}

pub struct Call {
    pub value: Value,
    pub notifications: [Option<Notification>; 5],
    pub initial_token: Option<usize>,
    pub finish: Option<(u32, u64)>,
}
impl Call {
    pub(crate) fn value(value: Value) -> Self {
        Self {
            value,
            notifications: [None; 5],
            initial_token: None,
            finish: None,
        }
    }
}
pub enum Error {
    Exception(&'static str, String),
    Fatal(String),
}
impl From<String> for Error {
    fn from(error: String) -> Self {
        Self::Fatal(error)
    }
}
pub(crate) fn operation(method: &str) -> Option<&str> {
    method.strip_prefix(CALL_PREFIX)
}
pub(crate) fn getter(method: &str) -> Option<&str> {
    method.strip_prefix("\0XHR.get.")
}
pub(crate) fn setter(method: &str) -> Option<&str> {
    method.strip_prefix("\0XHR.set.")
}
const HANDLERS: &[(&str, &str, &str)] = &[
    (
        "onloadstart",
        "\0XHR.get.onloadstart",
        "\0XHR.set.onloadstart",
    ),
    ("onprogress", "\0XHR.get.onprogress", "\0XHR.set.onprogress"),
    ("onabort", "\0XHR.get.onabort", "\0XHR.set.onabort"),
    ("onerror", "\0XHR.get.onerror", "\0XHR.set.onerror"),
    ("onload", "\0XHR.get.onload", "\0XHR.set.onload"),
    ("ontimeout", "\0XHR.get.ontimeout", "\0XHR.set.ontimeout"),
    ("onloadend", "\0XHR.get.onloadend", "\0XHR.set.onloadend"),
];
impl Runtime {
    fn request_function(
        &mut self,
        window: u32,
        operation: &'static str,
        name: &str,
        length: usize,
    ) -> Result<Value, Fault> {
        let allocation = self
            .allocate_host_function_with_length(window, operation, length)
            .map_err(Fault::new)?;
        if let Some(Function::Host {
            receiver_required, ..
        }) = self.functions.get_mut(allocation.id)
        {
            *receiver_required = true;
        }
        self.store_property(
            self.function_properties[allocation.id],
            "name".into(),
            Value::String(name.into()),
            Some((false, false, true)),
        )?;
        Ok(Value::Function(allocation.id))
    }
    pub(crate) fn define_xhr_interfaces(&mut self, window: u32) -> Result<(), String> {
        let marker = self.inhibit_transient_collection();
        let result = (|| {
            for (name, parent, constructible) in [
                ("XMLHttpRequestEventTarget", "EventTarget", false),
                ("XMLHttpRequestUpload", "XMLHttpRequestEventTarget", false),
                ("XMLHttpRequest", "XMLHttpRequestEventTarget", true),
            ] {
                let parent = *self
                    .native_constructor_prototypes
                    .get(&(window, parent))
                    .ok_or_else(|| Fault::new("Request parent interface is unavailable."))?;
                let parent_constructor = self.objects[parent]
                    .properties
                    .get("constructor")
                    .ok_or_else(|| Fault::new("Request parent constructor is unavailable."))?
                    .value
                    .as_value()?
                    .clone();
                let Value::Function(parent_constructor) = parent_constructor else {
                    return Err(Fault::new("Invalid request parent constructor."));
                };
                let allocation = self
                    .allocate_host_function_with_length(window, name, 0)
                    .map_err(Fault::new)?;
                if let Some(Function::Host {
                    constructible: flag,
                    ..
                }) = self.functions.get_mut(allocation.id)
                {
                    *flag = constructible;
                }
                let constructor = Value::Function(allocation.id);
                self.objects[self.function_properties[allocation.id]].prototype =
                    Some(Ordinary::Function(parent_constructor));
                let prototype = self.new_object(None)?;
                self.objects[prototype].prototype = Some(Ordinary::Object(parent));
                self.store_property(
                    prototype,
                    "constructor".into(),
                    constructor.clone(),
                    Some((false, true, true)),
                )?;
                self.store_property(
                    self.function_properties[allocation.id],
                    "prototype".into(),
                    Value::Object(prototype),
                    Some((false, false, false)),
                )?;
                self.store_symbol_property(
                    prototype,
                    self.symbol_to_string_tag.unwrap(),
                    Value::String(name.into()),
                    Some((false, false, true)),
                )?;
                self.native_constructor_prototypes
                    .insert((window, name), prototype);
                self.put_binding(
                    self.global_environment,
                    name.into(),
                    Some(constructor),
                    Declaration::Var,
                    false,
                )?;
                self.global_attributes
                    .insert(name.into(), (false, true, true));
                if name == "XMLHttpRequestEventTarget" {
                    for &(name, get, set) in HANDLERS {
                        self.define_host_attribute(prototype, window, name, get, Some(set))?;
                    }
                }
                if name == "XMLHttpRequest" {
                    for (name, get, set) in [
                        (
                            "onreadystatechange",
                            "\0XHR.get.onreadystatechange",
                            Some("\0XHR.set.onreadystatechange"),
                        ),
                        ("readyState", "\0XHR.get.readyState", None),
                        ("timeout", "\0XHR.get.timeout", Some("\0XHR.set.timeout")),
                        (
                            "withCredentials",
                            "\0XHR.get.withCredentials",
                            Some("\0XHR.set.withCredentials"),
                        ),
                        ("upload", "\0XHR.get.upload", None),
                        ("responseURL", "\0XHR.get.responseURL", None),
                        ("status", "\0XHR.get.status", None),
                        ("statusText", "\0XHR.get.statusText", None),
                        (
                            "responseType",
                            "\0XHR.get.responseType",
                            Some("\0XHR.set.responseType"),
                        ),
                        ("response", "\0XHR.get.response", None),
                        ("responseText", "\0XHR.get.responseText", None),
                        ("responseXML", "\0XHR.get.responseXML", None),
                    ] {
                        self.define_host_attribute(prototype, window, name, get, set)?;
                    }
                    for (name, operation, length) in [
                        ("open", "\0XHR.call.open", 2),
                        ("setRequestHeader", "\0XHR.call.setRequestHeader", 2),
                        ("send", "\0XHR.call.send", 0),
                        ("abort", "\0XHR.call.abort", 0),
                        ("getResponseHeader", "\0XHR.call.getResponseHeader", 1),
                        (
                            "getAllResponseHeaders",
                            "\0XHR.call.getAllResponseHeaders",
                            0,
                        ),
                        ("overrideMimeType", "\0XHR.call.overrideMimeType", 1),
                    ] {
                        let function = self.request_function(window, operation, name, length)?;
                        self.store_property(
                            prototype,
                            name.into(),
                            function,
                            Some((true, true, true)),
                        )?;
                    }
                    for (name, value) in [
                        ("UNSENT", 0),
                        ("OPENED", 1),
                        ("HEADERS_RECEIVED", 2),
                        ("LOADING", 3),
                        ("DONE", 4),
                    ] {
                        for object in [prototype, self.function_properties[allocation.id]] {
                            self.store_property(
                                object,
                                name.into(),
                                Value::Number(f64::from(value)),
                                Some((true, false, false)),
                            )?;
                        }
                    }
                }
            }
            Ok(())
        })();
        self.restore_transient_marker(marker);
        result.map_err(Fault::display)
    }
    fn request_fault(&mut self, error: Error) -> Result<Fault, Fault> {
        Ok(match error {
            Error::Fatal(error) => Fault::new(error),
            Error::Exception(kind, message) if matches!(kind, "TypeError" | "RangeError") => {
                Fault::exception(kind, message)
            }
            Error::Exception(kind, message) => {
                Fault::thrown(self.native_dom_exception(kind, &message)?)
            }
        })
    }
    fn request_document_bytes(&mut self, markup: Value) -> Result<Vec<u8>, Fault> {
        use super::fetch_body::body_storage;
        const CHECK_INTERVAL: usize = 2048;

        let units = match markup {
            Value::String(text) => {
                self.work(text.len())?;
                self.fetch_body_room(body_storage(text.capacity())?)?;
                self.check_execution_time()?;
                return Ok(text.into_bytes());
            }
            Value::StringUnits(units) => units,
            _ => return Err(Fault::new("Document serialization did not produce markup.")),
        };
        let unit_storage = units.capacity().checked_mul(size_of::<u16>())
            .ok_or_else(|| Fault::new("Document request markup storage overflow."))?;
        let room = |runtime: &Self, bytes| {
            let total = unit_storage.checked_add(body_storage(bytes)?)
                .ok_or_else(|| Fault::new("Document request storage overflow."))?;
            runtime.fetch_body_room(total)
        };
        self.work(units.len().saturating_mul(2))?;
        let scalars = || char::decode_utf16(units.iter().copied())
            .map(|unit| unit.unwrap_or(char::REPLACEMENT_CHARACTER));
        let mut length = 0usize;
        for (index, scalar) in scalars().enumerate() {
            if index % CHECK_INTERVAL == 0 {
                self.check_execution_time()?;
            }
            length = length.checked_add(scalar.len_utf8())
                .ok_or_else(|| Fault::new("Document request byte length overflow."))?;
        }
        room(self, length)?;
        self.work(length)?;
        self.check_execution_time()?;
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(length)
            .map_err(|_| Fault::new("Cannot reserve Document request bytes."))?;
        room(self, bytes.capacity())?;
        for (index, scalar) in scalars().enumerate() {
            if index % CHECK_INTERVAL == 0 {
                self.check_execution_time()?;
            }
            bytes.extend_from_slice(scalar.encode_utf8(&mut [0; 4]).as_bytes());
        }
        self.check_execution_time()?;
        Ok(bytes)
    }

    fn request_string(
        &mut self,
        value: Value,
        byte_string: bool,
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let primitive = self.primitive_with_hint(value, true, host)?;
        self.work(primitive.bytes())?;
        let text = match primitive {
            Value::StringUnits(units) => {
                if byte_string && units.iter().any(|&unit| unit > 255) {
                    return Err(Fault::exception(
                        "TypeError",
                        "ByteString contains a value above255.",
                    ));
                }
                let mut text = String::new();
                for character in std::char::decode_utf16(units.iter().copied()) {
                    let character = character.unwrap_or('\u{fffd}');
                    let mut bytes = [0; 4];
                    self.append_string(&mut text, character.encode_utf8(&mut bytes))?;
                }
                text
            }
            value => value.script_text()?,
        };
        if byte_string && text.chars().any(|value| u32::from(value) > 255) {
            return Err(Fault::exception(
                "TypeError",
                "ByteString contains a value above255.",
            ));
        }
        self.checked_value(Value::String(text))
    }
    pub(super) fn get_request_response(
        &mut self,
        object: u32,
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let (owner, kind) = match host.request_response_data(object) {
            None => return host.call(object, "\0XHR.get.response", &[]).map_err(Fault::new),
            Some(ResponseData::Empty) => return Ok(Value::Null),
            Some(ResponseData::Cached(value)) => return self.copy_value(value),
            Some(ResponseData::Bytes { owner, kind, .. }) => (owner, kind),
        };
        let realm = self.window_realms.get(&owner).copied()
            .ok_or_else(|| Fault::new("Request response owner realm is unavailable."))?;
        let value = self.with_intrinsic_realm(realm, |runtime| {
            if kind == ResponseKind::Blob {
                runtime.ensure_global_intrinsics("Blob")?;
            }
            let mut materialize = |runtime: &mut Runtime| {
                let media_type = if kind == ResponseKind::Blob {
                    let storage_room = runtime.limits.heap.retained_values.saturating_sub(runtime.value_bytes);
                    Some(host.request_blob_media_type(object, storage_room).map_err(Fault::new)?)
                } else {
                    None
                };
                let Some(ResponseData::Bytes { kind: actual, bytes, .. }) = host.request_response_data(object) else {
                    return Err(Fault::new("Native request response changed during materialization."));
                };
                if actual != kind {
                    return Err(Fault::new("Native response type changed during materialization."));
                }
                match kind {
                    ResponseKind::ArrayBuffer => {
                        // Real allocation failure is an XHR response failure. Work,
                        // storage and other interpreter refusals remain fatal.
                        let Some(buffer) = runtime.try_new_buffer(bytes.len())? else {
                            return Ok(None);
                        };
                        runtime.buffer_bytes_mut(buffer)?.copy_from_slice(bytes);
                        Ok(Some(Value::Object(buffer)))
                    }
                    ResponseKind::Blob => {
                        let media_type = media_type.ok_or_else(|| Fault::new("Native Blob response MIME is unavailable."))?;
                        let value = runtime.blob_from_native_bytes(bytes, media_type)?;
                        host.cache_request_response(object, Some(value.clone())).map_err(Fault::new)?;
                        runtime.pin_exported_value(&value);
                        Ok(Some(value))
                    }
                    ResponseKind::Json => {
                        let text = runtime.decode_body_utf8(bytes)?;
                        // This intrinsic path ignores replaced global JSON.parse
                        // and performs no author conversion or reviver callback.
                        match runtime.json_parse_builtin(&[Value::String(text)], host) {
                            Ok(value) => Ok(Some(value)),
                            Err(error) if error.exception.is_some() => Ok(Some(Value::Null)),
                            Err(error) => Err(error),
                        }
                    }
                }
            };
            if kind == ResponseKind::Blob {
                // Keep the new object unpublished until its cache is ready.
                runtime.prepare_fetch_values(materialize)
            } else {
                materialize(runtime)
            }
        })?;
        match value {
            None => {
                host.cache_request_response(object, None).map_err(Fault::new)?;
                Ok(Value::Null)
            }
            Some(Value::Null) => Ok(Value::Null),
            Some(value) if kind == ResponseKind::Blob => Ok(value),
            Some(value) => {
                let returned = self.copy_value(&value)?;
                host.cache_request_response(object, Some(value)).map_err(Fault::new)?;
                self.pin_exported_value(&returned);
                Ok(returned)
            }
        }
    }

    pub(super) fn call_request_operation(
        &mut self,
        object: u32,
        method: &str,
        args: &[Value],
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let mut converted = Vec::new();
        converted
            .try_reserve_exact(args.len())
            .map_err(|_| Fault::new("Could not reserve XHR arguments."))?;
        for value in args {
            converted.push(self.copy_value(value)?);
        }
        let operation = operation(method).unwrap_or("");
        let mut native_body = None;
        let mut document_body = None;
        if operation == "send" {
            if let Some(value) = converted.first().cloned() {
                if let Value::Object(id) = value {
                    native_body = self.native_body_input(id)?;
                }
                if native_body.is_none() && !matches!(value, Value::Null | Value::Undefined) {
                    match value {
                        Value::Host(handle) if host.tree_walker_node_type(handle) == Some(9) => {
                            document_body = Some(handle);
                        }
                        _ => converted[0] = self.request_string(value, false, host)?,
                    }
                }
            }
        } else {
            let indices: &[(usize, bool)] = match operation {
                "open" => &[(0, true), (1, false), (3, false), (4, false)],
                "setRequestHeader" => &[(0, true), (1, true)],
                "getResponseHeader" => &[(0, true)],
                "overrideMimeType" => &[(0, false)],
                _ => &[],
            };
            for &(index, bytes) in indices {
                if let Some(value) = converted.get(index).cloned() {
                    if operation == "open"
                        && index >= 3
                        && matches!(value, Value::Null | Value::Undefined)
                    {
                        converted[index] = Value::Null;
                    } else {
                        converted[index] = self.request_string(value, bytes, host)?;
                    }
                }
            }
        }
        let args = &converted;
        host.native_operation_caller(
            self.native_access_caller
                .unwrap_or_else(|| self.browser_global.map(|(window, _)| window)),
        );
        self.validate_native_access(object, host)?;
        let body = if native_body.is_some() || document_body.is_some() {
            let needs_body = match host.request_needs_body(object) {
                Ok(needs_body) => needs_body,
                Err(error) => return Err(self.request_fault(error)?),
            };
            if !needs_body {
                None
            } else if let Some(document) = document_body {
                self.check_execution_time()?;
                let markup = match host.request_document_markup(document) {
                    Ok(markup) => markup,
                    Err(error) => return Err(self.request_fault(error)?),
                };
                let bytes = self.request_document_bytes(markup)?;
                Some(SendBody {
                    bytes,
                    content_type: Some(std::borrow::Cow::Borrowed("text/html;charset=UTF-8")),
                    force_utf8: true,
                })
            } else if let Some(input) = native_body {
                let force_utf8 = matches!(input, super::fetch_body::Input::Params(_));
                let (bytes, content_type) = self.snapshot_body_input(input, host)?;
                Some(SendBody { bytes, content_type, force_utf8 })
            } else {
                None
            }
        } else {
            None
        };
        let call = match host.prepare_request_call(object, method, args, body) {
            Ok(call) => call,
            Err(error) => return Err(self.request_fault(error)?),
        };
        let result: Result<Value, Fault> = (|| {
            for (index, notification) in call.notifications.into_iter().enumerate() {
                let Some(notification) = notification else {
                    continue;
                };
                let token = if index == 0 {
                    match call.initial_token {
                        Some(token) => Some(token),
                        None => host
                            .begin_request_notification(notification)
                            .map_err(Fault::new)?,
                    }
                } else {
                    host.begin_request_notification(notification)
                        .map_err(Fault::new)?
                };
                if let Some(token) = token {
                    self.dispatch_native_event(token, host)?;
                }
            }
            Ok(call.value)
        })();
        if let Some((target, generation)) = call.finish {
            host.finish_request_abort(target, generation);
        }
        if result
            .as_ref()
            .is_err_and(|fault| fault.exception.is_none())
        {
            host.cancel_request_work();
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct ResponseHost {
        kind: ResponseKind,
        bytes: Vec<u8>,
        cache: Option<Value>,
        failed: bool,
        refuse_cache: bool,
    }
    impl Host for ResponseHost {
        fn get(&mut self,_:u32,_:&str)->Result<Value,String>{Err("Unexpected host getter".into())}
        fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{Err("Unexpected host setter".into())}
        fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{Err("Unexpected host call".into())}
        fn request_response_data(&self,_:u32)->Option<ResponseData<'_>> {
            Some(if self.failed {ResponseData::Empty} else if let Some(value)=&self.cache {ResponseData::Cached(value)} else {ResponseData::Bytes{owner:1,kind:self.kind,bytes:&self.bytes}})
        }
        fn request_blob_media_type(&mut self, _: u32, room: usize) -> Result<String, String> {
            let media_type = "application/x-response";
            if media_type.len() > room {
                return Err("Blob MIME storage refusal".into());
            }
            Ok(media_type.into())
        }
        fn cache_request_response(&mut self,_:u32,value:Option<Value>)->Result<(),String> {
            if self.refuse_cache {
                return Err("Refused response cache".into());
            }
            self.failed=value.is_none();self.cache=value;Ok(())
        }
    }
    #[test]
    fn xhr_binary_safety_refusal_stays_fatal_and_does_not_cache_or_fabricate_success() {
        let mut runtime=Runtime::for_test();runtime.window_realms.insert(1,None);
        let mut host=ResponseHost{kind:ResponseKind::ArrayBuffer,bytes:vec![0,255,128,65],cache:None,failed:false,refuse_cache:false};
        runtime.ensure_global_intrinsics("ArrayBuffer").unwrap();
        let limit=runtime.limits.heap.retained_values;
        runtime.limits.heap.retained_values=runtime.value_bytes+3;
        let objects=runtime.objects.len();
        let error=runtime.get_request_response(7,&mut host).unwrap_err();
        assert!(error.exception.is_none());assert!(error.message.contains("Retained value limit"));
        assert!(host.cache.is_none()&&!host.failed);assert_eq!(runtime.objects.len(),objects);
        runtime.limits.heap.retained_values=limit;
        let Value::Object(id)=runtime.get_request_response(7,&mut host).unwrap() else {panic!("Real ArrayBuffer expected")};
        assert_eq!(runtime.buffer_bytes(id).unwrap(),&[0,255,128,65]);
        assert!(matches!(runtime.get_request_response(7,&mut host).unwrap(),Value::Object(cached) if cached==id));
    }
    #[test]
    fn xhr_blob_storage_and_cache_refusal_leave_no_object_and_allow_retry() {
        let mut runtime = Runtime::for_test();
        runtime.window_realms.insert(1, None);
        runtime.ensure_global_intrinsics("Blob").unwrap();
        let mut host = ResponseHost {
            kind: ResponseKind::Blob,
            bytes: vec![255; 4097],
            cache: None,
            failed: false,
            refuse_cache: false,
        };
        let allowance = runtime.limits.heap.retained_values;
        let retained = runtime.value_bytes;
        let objects = runtime.objects.len();
        runtime.limits.heap.retained_values = retained + 64;
        assert!(runtime.get_request_response(7, &mut host).is_err());
        assert!(host.cache.is_none());
        assert_eq!(runtime.objects.len(), objects);
        assert_eq!(runtime.value_bytes, retained);

        runtime.limits.heap.retained_values = allowance;
        host.refuse_cache = true;
        assert!(runtime.get_request_response(7, &mut host).is_err());
        assert!(host.cache.is_none());
        assert_eq!(runtime.objects.len(), objects);
        assert_eq!(runtime.value_bytes, retained);

        host.refuse_cache = false;
        let Value::Object(id) = runtime.get_request_response(7, &mut host).unwrap() else {
            panic!("Expected a native Blob");
        };
        assert_eq!(runtime.objects[id].blob.as_ref().unwrap().bytes(), &host.bytes);
        assert!(matches!(runtime.get_request_response(7, &mut host).unwrap(), Value::Object(cached) if cached == id));
    }

    #[test]
    fn xhr_json_syntax_returns_null_but_work_and_storage_failures_remain_fatal() {
        let mut runtime=Runtime::for_test();runtime.window_realms.insert(1,None);
        let mut host=ResponseHost{kind:ResponseKind::Json,bytes:b"{invalid}".to_vec(),cache:None,failed:false,refuse_cache:false};
        assert!(matches!(runtime.get_request_response(7,&mut host).unwrap(),Value::Null));assert!(host.cache.is_none());
        host.bytes=b"{\"body\":[1,2,3]}".to_vec();
        let limit=runtime.limits.heap.retained_values;runtime.limits.heap.retained_values=runtime.value_bytes;
        let error=runtime.get_request_response(7,&mut host).unwrap_err();
        assert!(error.exception.is_none());assert!(host.cache.is_none()&&!host.failed);
        runtime.limits.heap.retained_values=limit;
        assert!(matches!(runtime.get_request_response(7,&mut host).unwrap(),Value::Object(_)));
    }
}
