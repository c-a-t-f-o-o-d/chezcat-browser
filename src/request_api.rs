//! Native Fetch Request values. Constructing a value never starts network work.
//! https://fetch.spec.whatwg.org/#request-class
use super::fetch_body::{content_type_scratch, Backing, BodyValueKind, BufferedBody, Input};
use super::fetch_body_stream::Owner;
use super::function_reachability::Edge;
use super::headers_api::{self, Guard, Pair};
use super::*;
use crate::http::script_request::forbidden_fetch_method;
#[path = "fetch_data_url.rs"]
pub(super) mod fetch_data_url;

pub(super) enum PreparedFetch {
    Network(crate::script_request_core::FetchStart, Option<usize>),
    Data {
        parsed: fetch_data_url::Parsed,
        owner: u32,
        signal: Option<u32>,
        source_body: Option<usize>,
    },
}

#[derive(Default)]
pub(super) struct Roots {
    prototype: Option<usize>,
}

impl Roots {
    pub(super) fn reachability_edges(&self, add: &mut impl FnMut(Edge)) {
        if let Some(id) = self.prototype {
            add(Edge::Object(id));
        }
    }
}

pub(super) struct Data {
    fields: Fields,
    owner: u32,
    headers: usize,
    signal: u32,
    pub(super) body: BufferedBody,
}

impl Data {
    pub(super) fn reachability_edges(&self, add: &mut impl FnMut(Edge)) {
        add(Edge::Object(self.headers));
        if let Some(stream) = self.body.stream {
            add(Edge::Object(stream));
        }
        if let Some(source) = self.body.request_source {
            add(Edge::Object(source));
        }
        self.body.reachability_edges(add);
    }
}

struct Fields {
    url: String,
    method: String,
    referrer: String,
    referrer_policy: &'static str,
    referrer_owner: Option<crate::script_request_core::ReferrerOwner>,
    mode: &'static str,
    credentials: &'static str,
    cache: &'static str,
    redirect: &'static str,
    integrity: Value,
    keepalive: bool,
}

impl Fields {
    fn new(url: String) -> Self {
        Self {
            url,
            method: "GET".into(),
            referrer: "about:client".into(),
            referrer_policy: "",
            referrer_owner: None,
            mode: "cors",
            credentials: "same-origin",
            cache: "default",
            redirect: "follow",
            integrity: Value::String(String::new()),
            keepalive: false,
        }
    }

    fn storage(&self) -> usize {
        self.url
            .capacity()
            .saturating_add(self.method.capacity())
            .saturating_add(self.referrer.capacity())
            .saturating_add(self.referrer_owner.as_ref().map_or(0, |owner| owner.origin.capacity()))
            .saturating_add(self.integrity.bytes())
    }
}

#[derive(Default)]
struct Init {
    present: bool,
    body: Option<Input>,
    cache: Option<&'static str>,
    credentials: Option<&'static str>,
    headers: Option<Vec<headers_api::Pair>>,
    integrity: Option<Value>,
    keepalive: Option<bool>,
    method: Option<String>,
    mode: Option<&'static str>,
    redirect: Option<&'static str>,
    referrer: Option<String>,
    referrer_policy: Option<&'static str>,
    signal: Option<Option<u32>>,
    window_non_null: bool,
}

impl Init {
    fn storage(&self) -> Result<usize, Fault> {
        let mut held = self
            .headers
            .as_ref()
            .map(headers_api::bytes)
            .transpose()?
            .unwrap_or(0);
        for n in [
            match &self.body {
                Some(Input::Text(text)) => text.capacity(),
                _ => 0,
            },
            self.integrity.as_ref().map_or(0, Value::bytes),
            self.method.as_ref().map_or(0, String::capacity),
            self.referrer.as_ref().map_or(0, String::capacity),
        ] {
            held = held
                .checked_add(n)
                .ok_or_else(|| Fault::new("Request init storage overflow."))?;
        }
        Ok(held)
    }
}

struct RequestParts {
    owner: u32,
    fields: Fields,
    prototype: Option<Ordinary>,
    source: Option<usize>,
    inherited_body: bool,
    inherited_headers: Option<usize>,
    replacement_body: bool,
    signal_source: Option<u32>,
    body_input: Input,
    header_input: Option<Vec<Pair>>,
    guard: Guard,
    init_present: bool,
}

#[derive(Clone, Copy)]
pub(super) enum Op {
    Constructor,
    Fetch,
    Get(&'static str),
    Clone,
    Consume(&'static str),
    ReadValue(BodyValueKind),
}

impl Op {
    pub(super) fn arity(self) -> usize {
        usize::from(matches!(self, Self::Constructor | Self::Fetch))
    }
}

const REFERRER_POLICIES: &[&str] = &[
    "",
    "no-referrer",
    "no-referrer-when-downgrade",
    "same-origin",
    "origin",
    "strict-origin",
    "origin-when-cross-origin",
    "strict-origin-when-cross-origin",
    "unsafe-url",
];

fn type_error(message: &str) -> Fault {
    Fault::exception("TypeError", message)
}

fn validate_method(mut method: String) -> Result<String, Fault> {
    if !crate::http_token::valid(&method) || forbidden_fetch_method(&method) {
        return Err(type_error("Invalid or forbidden Request method."));
    }
    if ["DELETE", "GET", "HEAD", "OPTIONS", "POST", "PUT"]
        .iter()
        .any(|standard| method.eq_ignore_ascii_case(standard))
    {
        method.make_ascii_uppercase();
    }
    Ok(method)
}

impl Runtime {
    pub(super) fn initialize_request_api(&mut self) -> Result<(), Fault> {
        let prototype = self.new_object(None)?;
        self.request_roots.prototype = Some(prototype);
        let constructor = self.native_function(Builtin::Request(Op::Constructor), "Request")?;
        self.put_binding(
            self.global_environment,
            "Request".into(),
            Some(constructor),
            Declaration::Var,
            false,
        )?;
        self.constructor_prototype("Request", Value::Object(prototype))?;
        let fetch = self.native_function(Builtin::Request(Op::Fetch), "fetch")?;
        self.put_binding(
            self.global_environment,
            "fetch".into(),
            Some(fetch),
            Declaration::Var,
            false,
        )?;
        for name in [
            "method",
            "url",
            "headers",
            "destination",
            "referrer",
            "referrerPolicy",
            "mode",
            "credentials",
            "cache",
            "redirect",
            "integrity",
            "keepalive",
            "isReloadNavigation",
            "isHistoryNavigation",
            "signal",
            "duplex",
            "body",
            "bodyUsed",
        ] {
            let Value::Function(get) =
                self.native_function(Builtin::Request(Op::Get(name)), &format!("get {name}"))?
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
        for (name, op) in [
            ("clone", Op::Clone),
            ("text", Op::Consume("text")),
            ("json", Op::Consume("json")),
            ("arrayBuffer", Op::Consume("arrayBuffer")),
            ("bytes", Op::Consume("bytes")),
            ("blob", Op::ReadValue(BodyValueKind::Blob)),
            ("formData", Op::ReadValue(BodyValueKind::FormData)),
        ] {
            let function = self.native_function(Builtin::Request(op), name)?;
            self.store_property(prototype, name.into(), function, Some((true, true, true)))?;
        }
        self.store_symbol_property(
            prototype,
            self.symbol_to_string_tag.unwrap(),
            Value::String("Request".into()),
            Some((false, false, true)),
        )?;
        Ok(())
    }

    fn request_enum(
        &mut self,
        value: Value,
        values: &'static [&'static str],
        host: &mut dyn Host,
    ) -> Result<&'static str, Fault> {
        let text = self.primitive_with_hint(value, true, host)?;
        self.work(text.bytes())?;
        let text = text.script_text()?;
        values
            .iter()
            .copied()
            .find(|&accepted| text == accepted)
            .ok_or_else(|| type_error("Invalid RequestInit enumeration value."))
    }

    fn request_read_init(
        &mut self,
        value: &Value,
        host: &mut dyn Host,
        caller: Option<u32>,
    ) -> Result<Init, Fault> {
        let mut init = Init::default();
        if matches!(value, Value::Null | Value::Undefined) {
            return Ok(init);
        }
        if Ordinary::from_value(value).is_none() && !matches!(value, Value::Host(_)) {
            return Err(type_error("RequestInit requires a dictionary object."));
        }
        // Web IDL gets and converts inherited dictionary members in lexical order.
        for name in [
            "body",
            "cache",
            "credentials",
            "duplex",
            "headers",
            "integrity",
            "keepalive",
            "method",
            "mode",
            "priority",
            "redirect",
            "referrer",
            "referrerPolicy",
            "signal",
            "window",
        ] {
            self.headers_hold(init.storage()?, |runtime| {
                let receiver = runtime.copy_value(value)?;
                let value =
                    runtime.read_reference(&Reference::Property(receiver, name.into()), host)?;
                if matches!(value, Value::Undefined) {
                    return Ok(());
                }
                init.present = true;
                match name {
                    "body" => init.body = Some(runtime.fetch_body_input(value, host)?),
                    "cache" => {
                        init.cache = Some(runtime.request_enum(
                            value,
                            &[
                                "default",
                                "no-store",
                                "reload",
                                "no-cache",
                                "force-cache",
                                "only-if-cached",
                            ],
                            host,
                        )?)
                    }
                    "credentials" => {
                        init.credentials = Some(runtime.request_enum(
                            value,
                            &["omit", "same-origin", "include"],
                            host,
                        )?)
                    }
                    "duplex" => {
                        runtime.request_enum(value, &["half"], host)?;
                    }
                    "headers" => init.headers = Some(runtime.headers_input(value, host)?),
                    "integrity" => {
                        let text = runtime.primitive_with_hint(value, true, host)?;
                        runtime.work(text.bytes())?;
                        init.integrity = Some(match text {
                            text @ (Value::String(_) | Value::StringUnits(_)) => text,
                            other => Value::String(other.script_text()?),
                        });
                    }
                    "keepalive" => init.keepalive = Some(value.truthy()),
                    "method" => init.method = Some(runtime.headers_byte_string(value, host)?),
                    "mode" => {
                        init.mode = Some(runtime.request_enum(
                            value,
                            &["navigate", "same-origin", "no-cors", "cors"],
                            host,
                        )?)
                    }
                    "priority" => {
                        runtime.request_enum(value, &["high", "low", "auto"], host)?;
                    }
                    "redirect" => {
                        init.redirect = Some(runtime.request_enum(
                            value,
                            &["follow", "error", "manual"],
                            host,
                        )?)
                    }
                    "referrer" => init.referrer = Some(runtime.fetch_usv(value, host)?),
                    "referrerPolicy" => {
                        init.referrer_policy =
                            Some(runtime.request_enum(value, REFERRER_POLICIES, host)?)
                    }
                    "signal" => {
                        host.native_operation_caller(caller);
                        init.signal = Some(if matches!(value, Value::Null) {
                            None
                        } else {
                            Some(host.abort_signal_argument(&value).map_err(
                                |error| match error {
                                    abort_interface::ArgumentError::TypeError(message) => {
                                        type_error(&message)
                                    }
                                    abort_interface::ArgumentError::Fatal(message) => {
                                        Fault::new(message)
                                    }
                                },
                            )?)
                        });
                    }
                    "window" => init.window_non_null = !matches!(value, Value::Null),
                    _ => unreachable!(),
                }
                Ok(())
            })?;
        }
        Ok(init)
    }

    fn request_owner(&self) -> Result<u32, Fault> {
        self.browser_global
            .map(|(owner, _)| owner)
            .ok_or_else(|| Fault::new("Request requires an active browser settings object."))
    }

    fn request_fields_copy(&mut self, id: usize) -> Result<Fields, Fault> {
        let data = self.objects[id].request.as_ref().unwrap();
        let bytes = data.fields.storage();
        self.work(bytes)?;
        self.request_room(bytes)?;
        let fields = &self.objects[id].request.as_ref().unwrap().fields;
        let source_origin = fields.referrer_owner.as_ref().map_or("", |owner| owner.origin.as_str());
        let mut text = [String::new(), String::new(), String::new(), String::new()];
        for (output, value) in text
            .iter_mut()
            .zip([fields.url.as_str(), fields.method.as_str(), fields.referrer.as_str(), source_origin])
        {
            output
                .try_reserve_exact(value.len())
                .map_err(|_| Fault::new("Could not copy Request field."))?;
            output.push_str(value);
        }
        let [url, method, referrer, origin] = text;
        Ok(Fields {
            url,
            method,
            referrer,
            referrer_policy: fields.referrer_policy,
            referrer_owner: fields.referrer_owner.as_ref().map(|owner|
                crate::script_request_core::ReferrerOwner { document: owner.document, origin }),
            mode: fields.mode,
            credentials: fields.credentials,
            cache: fields.cache,
            redirect: fields.redirect,
            integrity: fields.integrity.clone(),
            keepalive: fields.keepalive,
        })
    }

    fn request_room(&self, storage: usize) -> Result<usize, Fault> {
        self.value_bytes
            .checked_add(storage)
            .filter(|n| *n <= self.limits.heap.retained_values)
            .ok_or_else(|| Fault::new("Request retained storage allowance exhausted."))
    }

    fn request_publish(
        &mut self,
        publish: impl FnOnce(&mut Self) -> Result<usize, Fault>,
    ) -> Result<usize, Fault> {
        self.ensure_global_intrinsics("Headers")?;
        let (objects, properties, value_bytes) =
            (self.objects.checkpoint(), self.properties, self.value_bytes);
        // Web IDL conversions have completed. Only unpublished native objects
        // are added here, and signal admission is the final fallible operation.
        let result = publish(self);
        if result.is_err() {
            self.objects.roll_back(&objects, &mut self.free_objects);
            self.properties = properties;
            self.value_bytes = value_bytes;
        }
        result
    }

    fn request_new(
        &mut self,
        fields: Fields,
        headers: usize,
        body: Option<Backing>,
        body_storage: usize,
        signal_source: Option<u32>,
        host: &mut dyn Host,
    ) -> Result<usize, Fault> {
        let owner = self.request_owner()?;
        let storage = size_of::<Data>()
            .checked_add(fields.storage())
            .and_then(|n| n.checked_add(body_storage))
            .ok_or_else(|| Fault::new("Request native storage overflow."))?;
        self.work(storage)?;
        self.request_room(storage)?;
        let id = self.new_object(None)?;
        let retained = self.request_room(storage)?;
        let caller = self.native_access_caller.unwrap_or(Some(owner));
        host.native_operation_caller(caller);
        let signal = host
            .new_dependent_signal(owner, signal_source.as_slice())
            .map_err(Fault::new)?;
        self.objects[id].request = Some(Box::new(Data {
            fields,
            owner,
            headers,
            signal,
            body: BufferedBody::from_backing(body),
        }));
        self.objects[id].prototype = self.request_roots.prototype.map(Ordinary::Object);
        self.value_bytes = retained;
        Ok(id)
    }

    fn prepare_request_parts(
        &mut self,
        args: &[Value],
        new_target: Option<usize>,
        host: &mut dyn Host,
    ) -> Result<RequestParts, Fault> {
        let input = args
            .first()
            .ok_or_else(|| type_error("Request requires an input."))?;
        let owner = self.request_owner()?;
        let caller = self.native_access_caller.unwrap_or(Some(owner));
        host.native_operation_caller(caller);
        host.validate_fetch_request_owner(owner)
            .map_err(Fault::new)?;
        // Input conversion precedes dictionary conversion, but URL parsing and
        // reading the internal Request state take place after both conversions.
        let source = match input {
            Value::Object(id) if self.object(*id)?.request.is_some() => {
                let original = self.objects[*id].request.as_ref().unwrap();
                host.validate_fetch_request_owner(original.owner)
                    .map_err(Fault::new)?;
                Some(*id)
            }
            _ => None,
        };
        let raw = if source.is_none() {
            let input = self.copy_value(input)?;
            Some(self.fetch_usv(input, host)?)
        } else {
            None
        };
        let init = self.headers_hold(raw.as_ref().map_or(0, String::capacity), |runtime| {
            runtime.request_read_init(args.get(1).unwrap_or(&Value::Undefined), host, caller)
        })?;
        let prototype = self.headers_hold(
            init.storage()?
                .saturating_add(raw.as_ref().map_or(0, String::capacity)),
            |runtime| runtime.deferred_instance_prototype(new_target, "Request", |realm| {
                realm.request_roots.prototype.map(Ordinary::Object)
            }, host),
        )?;
        host.native_operation_caller(caller);
        let (base, origin) = host.fetch_request_environment(owner).map_err(Fault::new)?;

        let mut fields = if let Some(id) = source {
            let original = self.objects[id].request.as_ref().unwrap();
            host.validate_fetch_request_owner(original.owner)
                .map_err(Fault::new)?;
            self.headers_hold(init.storage()?, |runtime| runtime.request_fields_copy(id))?
        } else {
            let url = self.request_value_url(raw.as_deref().unwrap(), &base)?;
            Fields::new(url)
        };
        let original = source.map(|id| self.objects[id].request.as_ref().unwrap());
        let inherited_headers = original.map(|data| data.headers);
        let inherited_signal = original.map(|data| data.signal);
        let inherited_body = original.is_some_and(|data| !data.body.is_null());
        let inherited_unusable =
            source.is_some_and(|id| self.fetch_body_unusable(Owner::Request(id)));

        if init.window_non_null {
            return Err(type_error("RequestInit.window must be null."));
        }
        if init.present {
            fields.referrer = "about:client".into();
            fields.referrer_policy = "";
            fields.referrer_owner = None;
        }
        if let Some(referrer) = &init.referrer {
            fields.referrer = if referrer.is_empty() {
                String::new()
            } else if referrer == "about:client" {
                "about:client".into()
            } else {
                self.fetch_request_url(referrer, &base, Some(&origin))?
            };
        }
        if let Some(policy) = init.referrer_policy {
            fields.referrer_policy = policy;
            if !fields.referrer.is_empty() && !matches!(policy, "" | "no-referrer") {
                fields.referrer_owner = host.explicit_fetch_referrer_document(owner).map(|document|
                    crate::script_request_core::ReferrerOwner { document, origin });
            }
        }
        if let Some(mode) = init.mode {
            fields.mode = mode;
        }
        if fields.mode == "navigate" {
            return Err(type_error("Script cannot construct a navigation Request."));
        }
        if let Some(credentials) = init.credentials {
            fields.credentials = credentials;
        }
        if let Some(cache) = init.cache {
            fields.cache = cache;
        }
        if fields.cache == "only-if-cached" && fields.mode != "same-origin" {
            return Err(type_error(
                "only-if-cached requires same-origin Request mode.",
            ));
        }
        if let Some(redirect) = init.redirect {
            fields.redirect = redirect;
        }
        if let Some(integrity) = init.integrity {
            fields.integrity = integrity;
        }
        if let Some(keepalive) = init.keepalive {
            fields.keepalive = keepalive;
        }
        if let Some(method) = init.method {
            fields.method = validate_method(method)?;
        }
        let guard = if fields.mode == "no-cors" {
            if !matches!(fields.method.as_str(), "GET" | "HEAD" | "POST") {
                return Err(type_error(
                    "Method is not permitted in no-cors Request mode.",
                ));
            }
            Guard::RequestNoCors
        } else {
            Guard::Request
        };
        let replacement_body = matches!(&init.body, Some(body) if !matches!(body, Input::Null));
        if (replacement_body || inherited_body) && matches!(fields.method.as_str(), "GET" | "HEAD")
        {
            return Err(type_error("GET and HEAD Requests cannot have a body."));
        }
        if !replacement_body && inherited_unusable {
            return Err(type_error("Request body is disturbed or locked."));
        }

        Ok(RequestParts {
            owner,
            fields,
            prototype,
            source,
            inherited_body,
            inherited_headers,
            replacement_body,
            signal_source: init.signal.unwrap_or(inherited_signal),
            body_input: init.body.unwrap_or(Input::Null),
            header_input: init.headers,
            guard,
            init_present: init.present,
        })
    }

    pub(super) fn request_construct(
        &mut self,
        args: &[Value],
        new_target: Option<usize>,
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let RequestParts {
            fields, prototype, source, inherited_body, inherited_headers, replacement_body,
            signal_source, body_input, header_input, guard, init_present, ..
        } = self.prepare_request_parts(args, new_target, host)?;
        let body_text = match &body_input {
            Input::Text(text) => text.capacity(),
            _ => 0,
        };
        let field_storage = fields.storage();
        let initial_header_storage = header_input
            .as_ref()
            .map(headers_api::bytes)
            .transpose()?
            .unwrap_or(0);
        let held = field_storage
            .saturating_add(body_text)
            .saturating_add(initial_header_storage);
        let (body, content_type, storage) = self.headers_hold(held, |runtime| {
            runtime.ensure_global_intrinsics("Headers")?;
            runtime.fetch_body_extract(body_input, host)
        })?;
        let held = field_storage.saturating_add(storage).saturating_add(content_type_scratch(&content_type));
        let id = self.request_publish(|runtime| {
            let headers =
                runtime.headers_hold(held, |runtime| {
                    if !init_present {
                        if let Some(id) = inherited_headers {
                            return runtime.headers_clone_native(id);
                        }
                    }
                    if header_input.is_none()
                        && content_type.is_none()
                        && inherited_headers.is_none()
                    {
                        return runtime.headers_from_converted(Vec::new(), guard);
                    }
                    let pairs = match header_input {
                        Some(pairs) => pairs,
                        None => match inherited_headers {
                            Some(id) => runtime.headers_native_snapshot(id)?.0,
                            None => Vec::new(),
                        },
                    };
                    runtime.headers_list_with_default_type(pairs, guard, content_type.as_deref())
                })?;
            drop(content_type);
            let Value::Object(headers) = headers else {
                unreachable!()
            };
            runtime.request_new(fields, headers, body, storage, signal_source, host)
        })?;
        if let Some(prototype) = prototype {
            self.objects[id].prototype = Some(prototype);
        }
        if !replacement_body && inherited_body {
            let source_id = source.unwrap();
            let source = self.objects[source_id].request.as_mut().unwrap();
            let mut body = BufferedBody::from_backing(source.body.take());
            // A Request-to-Request proxy keeps its upstream reader locked
            // until this finite branch has drained or canceled the body.
            source.body.internally_locked = true;
            body.request_source = Some(source_id);
            self.objects[id].request.as_mut().unwrap().body = body;
        }
        Ok(Value::Object(id))
    }

    pub(super) fn request_id(&self, value: &Value, host: &mut dyn Host) -> Result<usize, Fault> {
        if let Value::Object(id) = value {
            if let Some(data) = &self.object(*id)?.request {
                let caller = self
                    .native_access_caller
                    .unwrap_or_else(|| self.browser_global.map(|(window, _)| window));
                host.native_operation_caller(caller);
                host.validate_fetch_request_owner(data.owner)
                    .map_err(Fault::new)?;
                return Ok(*id);
            }
        }
        Err(type_error(
            "Request operation has an incompatible receiver.",
        ))
    }

    fn request_clone(&mut self, id: usize, host: &mut dyn Host) -> Result<Value, Fault> {
        let data = self.objects[id].request.as_ref().unwrap();
        if self.fetch_body_unusable(Owner::Request(id)) {
            return Err(type_error("Request body is disturbed or locked."));
        }
        let (headers, signal, body) = (data.headers, data.signal, data.body.backing().cloned());
        let source = data.body.request_source;
        let realm = self.objects[id].realm;
        let clone = self.with_intrinsic_realm(realm, |runtime| {
            let fields = runtime.request_fields_copy(id)?;
            runtime
                .request_publish(|runtime| {
                    let headers = runtime.headers_hold(fields.storage(), |runtime| {
                        runtime.headers_clone_native(headers)
                    })?;
                    let Value::Object(headers) = headers else {
                        unreachable!()
                    };
                    runtime.request_new(fields, headers, body, 0, Some(signal), host)
                })
                .map(Value::Object)
        })?;
        if let Value::Object(clone) = clone {
            self.objects[clone]
                .request
                .as_mut()
                .unwrap()
                .body
                .request_source = source;
        }
        self.tee_buffered_body(Owner::Request(id));
        Ok(clone)
    }

    fn request_consume(
        &mut self,
        this: &Value,
        kind: &str,
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let id = self.request_id(this, host)?;
        let realm = self.objects[id].realm;
        if self.fetch_body_unusable(Owner::Request(id)) {
            return Err(type_error("Request body is disturbed or locked."));
        }
        self.prepare_buffered_proxy_finish(Owner::Request(id))?;
        let data = self.objects[id].request.as_mut().unwrap();
        let body = data.body.fully_read();
        self.finish_buffered_proxy(Owner::Request(id));
        self.fetch_body_consume(body, realm, kind, host)
    }

    fn prepare_native_fetch(
        &mut self,
        args: &[Value],
        host: &mut dyn Host,
    ) -> Result<PreparedFetch, Fault> {
        use crate::http::{ScriptMethod, ScriptOriginHeader, script_referrer};

        let RequestParts {
            owner, mut fields, source, inherited_body, inherited_headers, replacement_body,
            body_input, header_input, signal_source, guard, init_present, ..
        } = self.prepare_request_parts(args, None, host)?;
        let data_url = fields.url.starts_with("data:");
        let method = ScriptMethod::from_fetch(std::mem::take(&mut fields.method));
        if !matches!(fields.mode, "same-origin" | "cors" | "no-cors")
            || !matches!(fields.cache, "default" | "reload" | "no-store")
            || fields.keepalive
        {
            return Err(type_error("The requested Fetch options are unavailable."));
        }
        let inherit_document_referrer =
            !fields.referrer.is_empty() && fields.referrer_policy.is_empty();
        let read = matches!(method, ScriptMethod::Get | ScriptMethod::Head);
        let cache_mode = match fields.cache {
            "reload" => crate::http::FetchMode::FullReload,
            "no-store" => crate::http::FetchMode::NoStore,
            _ => crate::http::FetchMode::Normal,
        };
        let referrer_policy = if data_url || fields.referrer.is_empty() || fields.referrer_policy == "no-referrer"
            || inherit_document_referrer
        {
            None
        } else if read && (fields.mode == "same-origin" || fields.referrer_owner.is_some()) {
            Some(script_referrer::Policy::parse(fields.referrer_policy)
                .ok_or_else(|| type_error("This Fetch path requires an explicit referrer policy."))?)
        } else {
            return Err(type_error("This Fetch path requires a no-referrer request."));
        };
        let origin_header = if !data_url && fields.mode != "cors" && !matches!(method, ScriptMethod::Get | ScriptMethod::Head) {
            // Referrer suppression by an empty URL does not determine the
            // policy that Fetch uses to serialize Origin. Without a policy
            // here, that of the document decides once the request starts.
            if fields.referrer_policy == "no-referrer" {
                ScriptOriginHeader::Null
            } else if fields.mode == "same-origin" || fields.referrer_policy.is_empty() {
                ScriptOriginHeader::Owner
            } else {
                return Err(type_error("This Fetch mode requires an explicit no-referrer policy for Origin."));
            }
        } else {
            ScriptOriginHeader::Owner
        };
        let credentials = match fields.credentials {
            "omit" => crate::http::ScriptCredentials::Omit,
            "include" => crate::http::ScriptCredentials::Include,
            _ => crate::http::ScriptCredentials::SameOrigin,
        };
        // Credentials and the cookie partition apply independently of
        // whether script may observe the response.
        let target_scope = match fields.mode {
            "cors" => crate::script_request_core::TargetScope::Cors,
            "no-cors" => crate::script_request_core::TargetScope::NoCors,
            _ => crate::script_request_core::TargetScope::SameOrigin,
        };
        let redirect = match fields.redirect {
            "error" => crate::http::ScriptRedirect::Error,
            "manual" => crate::http::ScriptRedirect::Manual,
            _ => crate::http::ScriptRedirect::Follow,
        };
        let target = if data_url { None } else {
            Some(crate::url::parse(&fields.url).map_err(|error| type_error(&error))?.0)
        };
        let parsed_data = if data_url {
            Some(fetch_data_url::parse(&fields.url).map_err(|error| type_error(&error))?)
        } else { None };
        let source_body = source.filter(|_| inherited_body && !replacement_body);
        let body_text = match &body_input {
            Input::Text(text) => text.capacity(),
            _ => 0,
        };
        let held = fields.storage()
            .saturating_add(method.retained_bytes())
            .saturating_add(body_text)
            .saturating_add(header_input.as_ref().map(headers_api::bytes).transpose()?.unwrap_or(0));
        let (body, content_type) = self.headers_hold(held, |runtime| {
            if let Some(source) = source_body {
                runtime.prepare_buffered_proxy_finish(Owner::Request(source))?;
                let backing = runtime.objects[source].request.as_ref().unwrap().body.backing()
                    .cloned()
                    .ok_or_else(|| type_error("Fetch requires an available buffered request body."))?;
                let length = backing.len();
                runtime.work(length)?;
                runtime.fetch_body_room(length)?;
                let mut bytes = Vec::new();
                bytes.try_reserve_exact(length)
                    .map_err(|_| Fault::new("Could not reserve the Fetch upload snapshot."))?;
                runtime.fetch_body_room(bytes.capacity())?;
                bytes.extend_from_slice(&backing);
                return Ok((bytes, None));
            }
            let (backing, content_type, _) = runtime.fetch_body_extract(body_input, host)?;
            let body = backing.map_or_else(Vec::new, |bytes| {
                std::rc::Rc::try_unwrap(bytes).expect("new Fetch body owned by request admission")
            });
            Ok((body, content_type))
        })?;
        let held = fields.storage()
            .saturating_add(method.retained_bytes())
            .saturating_add(body.capacity())
            .saturating_add(content_type_scratch(&content_type));
        let headers = self.headers_hold(held, |runtime| {
            let pairs = match header_input {
                Some(pairs) => pairs,
                None => match inherited_headers {
                    Some(id) => runtime.headers_native_snapshot(id)?.0,
                    None => Vec::new(),
                },
            };
            if init_present || content_type.is_some() {
                runtime.headers_hold(headers_api::bytes(&pairs)?, |runtime| {
                    runtime.guard_converted_headers(pairs, guard, content_type.as_deref())
                })
            } else {
                Ok(pairs)
            }
        })?;
        let scratch = if matches!(&fields.integrity, Value::StringUnits(_)) {
            fields.storage().saturating_add(method.retained_bytes())
                .saturating_add(body.capacity()).saturating_add(headers_api::bytes(&headers)?)
        } else {
            0
        };
        let integrity = match fields.integrity {
            Value::String(text) => text,
            Value::StringUnits(units) => {
                // Keep the original DOMString on Request. For this private
                // ASCII grammar, other code units only invalidate their token.
                let mut text = String::new();
                self.fetch_body_room(scratch.saturating_add(units.len()))?;
                text.try_reserve_exact(units.len())
                    .map_err(|_| Fault::new("Could not reserve Fetch integrity metadata."))?;
                self.fetch_body_room(scratch.saturating_add(text.capacity()))?;
                for batch in units.chunks(4096) {
                    self.step()?;
                    self.work(batch.len())?;
                    text.extend(batch.iter().map(|&unit| {
                        if unit <= 0x7f { char::from(unit as u8) } else { '\0' }
                    }));
                }
                text
            }
            _ => unreachable!("Request integrity is a converted DOMString"),
        };
        if data_url {
            let parsed = parsed_data.expect("data URL was parsed before body staging");
            self.work(parsed.body.len())?;
            self.fetch_body_room(parsed.body.capacity())?;
            if !integrity.is_empty() {
                crate::subresource_integrity::verify(&integrity, true, &parsed.body, &|| Ok(()))
                    .map_err(|error| type_error(&error))?;
            }
            return Ok(PreparedFetch::Data { parsed, owner, signal: signal_source, source_body });
        }
        Ok(PreparedFetch::Network(crate::script_request_core::FetchStart {
            owner,
            signal: signal_source,
            target: target.expect("HTTP Fetch target was parsed"),
            outgoing: crate::http::ScriptRequest { method, headers, body },
            credentials,
            redirect,
            origin_header,
            document_policy: fields.referrer_policy.is_empty(),
            target_scope,
            cache_mode,
            integrity,
            referrer: match (referrer_policy, fields.referrer_owner) {
                (Some(policy), Some(owner)) if target_scope != crate::script_request_core::TargetScope::SameOrigin =>
                    crate::script_request_core::FetchReferrer::ExplicitWithOwner { policy, source: fields.referrer, owner },
                (Some(policy), _) => crate::script_request_core::FetchReferrer::Explicit(
                    script_referrer::Spec::from_request(policy, fields.referrer)),
                (None, _) if inherit_document_referrer =>
                    crate::script_request_core::FetchReferrer::InheritFromDocument(fields.referrer),
                (None, _) => crate::script_request_core::FetchReferrer::Omit,
            },
        }, source_body))
    }

    fn fetch_data_response(
        &mut self,
        parsed: fetch_data_url::Parsed,
        owner: u32,
        signal: Option<u32>,
        source_body: Option<usize>,
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let (token, promise) = self.new_unpublished_native_promise()?;
        let Value::Object(promise_id) = &promise else { unreachable!() };
        let promise_id = *promise_id;
        let marker = self.transient_marker();
        let result = (|| {
            self.push_transient_value(&promise)?;
            match host.admit_local_fetch(owner, signal) {
                Ok(Some(reason)) => {
                    self.reject_fetch_with_reason(&token, reason)?;
                    return Ok(());
                }
                Ok(None) => {}
                Err(NativePromiseFailure::Dom(name, message)) => {
                    let reason = self.native_dom_exception(name, message)?;
                    self.reject_fetch_with_reason(&token, reason)?;
                    return Ok(());
                }
                Err(NativePromiseFailure::Fatal(error)) => return Err(Fault::new(error)),
            }
            let response = self.prepare_rooted_data_response(parsed)?;
            if let Some(source) = source_body {
                let body = self.objects[source].request.as_mut().unwrap().body.take();
                self.finish_buffered_proxy(Owner::Request(source));
                self.release_body_backing(body)?;
            }
            if let Err(error) = self.resolve_promise(promise_id, response, host) {
                self.with_promise_exception(error, |runtime, reason| {
                    runtime.promise_settle(promise_id, reason, true)
                })?;
            }
            Ok(())
        })();
        self.restore_transient_marker(marker);
        if let Err(error) = result {
            self.discard_unpublished_native_promise(&token);
            return Err(error);
        }
        self.pin_exported_value(&promise);
        Ok(promise)
    }

    pub(super) fn window_fetch(
        &mut self,
        args: &[Value],
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let prepared = match self.prepare_native_fetch(args, host) {
            Ok(request) => request,
            Err(error) => return self.rejected_native_operation(error),
        };
        let (request, source_body) = match prepared {
            PreparedFetch::Network(request, source_body) => (request, source_body),
            PreparedFetch::Data { parsed, owner, signal, source_body } =>
                return self.fetch_data_response(parsed, owner, signal, source_body, host),
        };
        let snapshot_bytes = request.outgoing.payload_bytes()
            .saturating_add(request.integrity.capacity())
            .saturating_add(request.target.host.capacity())
            .saturating_add(request.target.path.capacity())
            .saturating_add(request.target.query.as_ref().map_or(0, String::capacity))
            .saturating_add(request.referrer.owned_bytes());
        let (token, promise, marker, admission) = self.headers_hold(snapshot_bytes, |runtime| {
            let (token, promise) = runtime.new_unpublished_native_promise()?;
            let marker = runtime.transient_marker();
            let admission = runtime.push_transient_value(&promise)
                .map(|()| host.admit_fetch(request, token.clone()));
            Ok((token, promise, marker, admission))
        })?;
        let settle = match admission {
            Err(error) => Err(error),
            Ok(Ok(Some(reason))) => self.reject_fetch_with_reason(&token, reason),
            Ok(Ok(None)) => {
                if let Some(source) = source_body {
                    // The finite source pipe has finished when the worker owns its snapshot.
                    let body = self.objects[source].request.as_mut().unwrap().body.take();
                    self.finish_buffered_proxy(Owner::Request(source));
                    self.release_body_backing(body)
                } else {
                    Ok(())
                }
            },
            Ok(Err(NativePromiseFailure::Dom(name, message))) => {
                self.restore_transient_marker(marker);
                self.discard_unpublished_native_promise(&token);
                return self.rejected_native_operation(Fault::exception(name, message));
            }
            Ok(Err(NativePromiseFailure::Fatal(error))) => Err(Fault::new(error)),
        };
        self.restore_transient_marker(marker);
        if let Err(error) = settle {
            self.discard_unpublished_native_promise(&token);
            return Err(error);
        }
        self.pin_exported_value(&promise);
        Ok(promise)
    }

    pub(super) fn request_builtin(
        &mut self,
        operation: Op,
        this: Value,
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        match operation {
            Op::Constructor => Err(type_error("Request requires new.")),
            Op::Fetch => unreachable!("fetch dispatches with its argument list"),
            Op::Clone => self.request_clone(self.request_id(&this, host)?, host),
            Op::ReadValue(kind) => {
                let id = match self.request_id(&this, host) {
                    Ok(id) => id,
                    Err(error) => return self.rejected_native_operation(error),
                };
                let owner = Owner::Request(id);
                if self.fetch_body_unusable(owner) {
                    return self.rejected_native_operation(type_error("Request body is disturbed or locked."));
                }
                let headers = self.objects[id].request.as_ref().unwrap().headers;
                self.take_buffered_body_value(owner, headers, kind, host)
            }
            Op::Consume(kind) => {
                let result = self.request_consume(&this, kind, host);
                self.resolved_native_operation(result, host)
            }
            Op::Get(name) => {
                let id = self.request_id(&this, host)?;
                let data = self.objects[id].request.as_ref().unwrap();
                let fields = &data.fields;
                let text = match name {
                    "method" => &fields.method,
                    "url" => &fields.url,
                    "referrer" => &fields.referrer,
                    "referrerPolicy" => fields.referrer_policy,
                    "mode" => fields.mode,
                    "credentials" => fields.credentials,
                    "cache" => fields.cache,
                    "redirect" => fields.redirect,
                    "destination" => "",
                    "duplex" => "half",
                    "headers" => return Ok(Value::Object(data.headers)),
                    "signal" => return Ok(Value::Host(data.signal)),
                    "keepalive" => return Ok(Value::Bool(fields.keepalive)),
                    "bodyUsed" => return Ok(Value::Bool(data.body.disturbed())),
                    "isReloadNavigation" | "isHistoryNavigation" => return Ok(Value::Bool(false)),
                    "integrity" => {
                        self.work(fields.integrity.bytes())?;
                        let value = self.objects[id]
                            .request
                            .as_ref()
                            .unwrap()
                            .fields
                            .integrity
                            .clone();
                        return self.checked_value(value);
                    }
                    "body" => return self.get_fetch_body_stream(Owner::Request(id)),
                    _ => unreachable!(),
                };
                let mut copy = String::new();
                let length = text.len();
                self.request_room(length)?;
                copy.try_reserve_exact(length)
                    .map_err(|_| Fault::new("Could not copy Request field."))?;
                copy.push_str(text);
                self.work(length)?;
                self.checked_value(Value::String(copy))
            }
        }
    }
}

#[cfg(test)]
#[path = "request_api_tests.rs"]
mod tests;
