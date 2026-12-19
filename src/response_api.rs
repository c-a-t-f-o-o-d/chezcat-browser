//! Native buffered Response values and genuine intrinsic Body promises.
//! Live network body completion supplies native bytes to Response consumers.
//! https://fetch.spec.whatwg.org/#response-class
use super::fetch_body::{content_type_scratch, Backing, BodyValueKind, BufferedBody, ContentType, Input};
use super::fetch_body_stream::Owner;
use super::function_reachability::Edge;
use super::headers_api::{self, Guard};
use super::*;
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
    status: u16,
    status_text: String,
    pub(super) headers: usize,
    pub(super) body: BufferedBody,
    url: String,
    kind: &'static str,
    redirected: bool,
}
impl Data {
    pub(super) fn reachability_edges(&self, add: &mut impl FnMut(Edge)) {
        add(Edge::Object(self.headers));
        if let Some(stream) = self.body.stream {
            add(Edge::Object(stream));
        }
        self.body.reachability_edges(add);
    }
}
#[derive(Clone, Copy)]
pub(super) enum Op {
    Constructor,
    Get(&'static str),
    Clone,
    Consume(&'static str),
    ReadValue(BodyValueKind),
    Error,
    Redirect,
    Json,
}
impl Op {
    pub(super) fn arity(self) -> usize {
        usize::from(matches!(self, Self::Redirect | Self::Json))
    }
}
struct Init {
    status: u16,
    status_text: String,
    headers: Vec<headers_api::Pair>,
}
fn type_error(message: &str) -> Fault {
    Fault::exception("TypeError", message)
}
impl Runtime {
    pub(super) fn initialize_response_api(&mut self) -> Result<(), Fault> {
        let prototype = self.new_object(None)?;
        self.response_roots.prototype = Some(prototype);
        let constructor = self.native_function(Builtin::Response(Op::Constructor), "Response")?;
        self.put_binding(
            self.global_environment,
            "Response".into(),
            Some(constructor.clone()),
            Declaration::Var,
            false,
        )?;
        self.constructor_prototype("Response", Value::Object(prototype))?;
        for name in [
            "type",
            "url",
            "redirected",
            "status",
            "ok",
            "statusText",
            "headers",
            "body",
            "bodyUsed",
        ] {
            let Value::Function(get) =
                self.native_function(Builtin::Response(Op::Get(name)), &format!("get {name}"))?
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
            ("text", Op::Consume("text")),
            ("json", Op::Consume("json")),
            ("arrayBuffer", Op::Consume("arrayBuffer")),
            ("bytes", Op::Consume("bytes")),
            ("blob", Op::ReadValue(BodyValueKind::Blob)),
            ("formData", Op::ReadValue(BodyValueKind::FormData)),
        ] {
            let f = self.native_function(Builtin::Response(op), name)?;
            self.store_property(prototype, name.into(), f, Some((true, true, true)))?;
        }
        let clone = self.native_function(Builtin::Response(Op::Clone), "clone")?;
        self.store_property(prototype, "clone".into(), clone, Some((true, true, true)))?;
        self.store_symbol_property(
            prototype,
            self.symbol_to_string_tag.unwrap(),
            Value::String("Response".into()),
            Some((false, false, true)),
        )?;
        let constructor = self.ordinary_id(Ordinary::from_value(&constructor).unwrap())?;
        for (name, op) in [("error", Op::Error), ("redirect", Op::Redirect), ("json", Op::Json)] {
            let f = self.native_function(Builtin::Response(op), name)?;
            self.store_property(constructor, name.into(), f, Some((true, true, true)))?;
        }
        Ok(())
    }
    fn response_room(&self, bytes: usize) -> Result<usize, Fault> {
        self.value_bytes
            .checked_add(bytes)
            .filter(|n| *n <= self.limits.heap.retained_values)
            .ok_or_else(|| Fault::new("Response retained storage allowance exhausted."))
    }
    fn response_copy(&mut self, text: &str) -> Result<String, Fault> {
        self.work(text.len())?;
        self.response_room(text.len())?;
        let mut out = String::new();
        out.try_reserve_exact(text.len())
            .map_err(|_| Fault::new("Could not reserve Response text."))?;
        out.push_str(text);
        Ok(out)
    }
    fn response_field_text(&mut self, id: usize, url: bool) -> Result<String, Fault> {
        let data = self.objects[id].response.as_ref().unwrap();
        let len = if url {
            data.url.len()
        } else {
            data.status_text.len()
        };
        self.work(len)?;
        self.response_room(len)?;
        let mut text = String::new();
        text.try_reserve_exact(len)
            .map_err(|_| Fault::new("Could not copy native Response text."))?;
        let data = self.objects[id].response.as_ref().unwrap();
        text.push_str(if url { &data.url } else { &data.status_text });
        Ok(text)
    }
    fn response_status(&mut self, value: Value, default: u16, host: &mut dyn Host) -> Result<u16, Fault> {
        if matches!(value, Value::Undefined) {
            return Ok(default);
        }
        let primitive = self.primitive_with_hint(value, false, host)?;
        self.work(primitive.bytes())?;
        let number = primitive.script_number()?;
        Ok(if number.is_finite() {
            number.trunc().rem_euclid(65536.0) as u16
        } else {
            0
        })
    }

    fn response_member(
        &mut self,
        init: &Value,
        name: &str,
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        if matches!(init, Value::Null | Value::Undefined) {
            return Ok(Value::Undefined);
        }
        if Ordinary::from_value(init).is_none() && !matches!(init, Value::Host(_)) {
            return Err(type_error("ResponseInit requires a dictionary object."));
        }
        let receiver = self.copy_value(init)?;
        self.read_reference(&Reference::Property(receiver, name.into()), host)
    }
    fn response_init(&mut self, init: &Value, host: &mut dyn Host) -> Result<Init, Fault> {
        // Web IDL dictionary members are read and converted in lexical order.
        let value = self.response_member(init, "headers", host)?;
        let headers = self.headers_input(value, host)?;
        self.headers_hold(headers_api::bytes(&headers)?, |runtime| {
            let value = runtime.response_member(init, "status", host)?;
            let status = runtime.response_status(value, 200, host)?;
            let value = runtime.response_member(init, "statusText", host)?;
            let status_text = if matches!(value, Value::Undefined) {
                String::new()
            } else {
                runtime.headers_byte_string(value, host)?
            };
            Ok(Init {
                status,
                status_text,
                headers,
            })
        })
    }
    fn response_new(&mut self, data: Data, body_storage: usize) -> Result<Value, Fault> {
        self.ensure_global_intrinsics("Response")?;
        let storage = std::mem::size_of::<Data>()
            .checked_add(data.status_text.capacity())
            .and_then(|n| n.checked_add(data.url.capacity()))
            .and_then(|n| n.checked_add(body_storage))
            .ok_or_else(|| Fault::new("Response native storage overflow."))?;
        self.work(storage)?;
        self.response_room(storage)?;
        let id = self.new_object(None)?;
        let retained = self.response_room(storage)?;
        self.objects[id].response = Some(Box::new(data));
        self.objects[id].prototype = self.response_roots.prototype.map(Ordinary::Object);
        self.value_bytes = retained;
        Ok(Value::Object(id))
    }
    fn response_finish(
        &mut self,
        init: Init,
        body: Option<Backing>,
        content_type: Option<ContentType>,
        storage: usize,
    ) -> Result<Value, Fault> {
        if !(200..=599).contains(&init.status) {
            return Err(Fault::exception(
                "RangeError",
                "Response status must be between 200 and 599.",
            ));
        }
        if init.status_text.chars().any(|c| {
            c != '\t'
                && !(0x20..=0x7e).contains(&u32::from(c))
                && !(0x80..=0xff).contains(&u32::from(c))
        }) {
            return Err(type_error("Invalid Response status text."));
        }
        let held = storage.saturating_add(init.status_text.capacity())
            .saturating_add(content_type_scratch(&content_type));
        let rejects_body = body.is_some() && matches!(init.status, 204 | 205 | 304);
        self.prepare_fetch_values(|runtime| {
            let inferred_type = content_type.as_deref().filter(|_| !rejects_body);
            let Value::Object(headers) = runtime.headers_hold(held, |runtime| {
                runtime.headers_response_list(init.headers, inferred_type)
            })? else { unreachable!() };
            drop(content_type);
            if rejects_body {
                return Err(type_error("A null-body Response status cannot have a body."));
            }
            runtime.response_new(
                Data {
                    status: init.status,
                    status_text: init.status_text,
                    headers,
                    body: BufferedBody::from_backing(body),
                    url: String::new(),
                    kind: "default",
                    redirected: false,
                },
                storage,
            )
        })
    }
    pub(super) fn prepare_rooted_network_response(
        &mut self,
        head: &crate::script_request_core::ResponseHead,
        body: BufferedBody,
    ) -> Result<Value, Fault> {
        self.ensure_global_intrinsics("Headers")?;
        self.ensure_global_intrinsics("Response")?;
        let status_text = self.response_copy(&head.status_text)?;
        let url = if head.kind == crate::http::script_request::ScriptResponseKind::Opaque {
            String::new()
        } else {
            head.url.display()
        };
        let mut fields = Vec::new();
        fields
            .try_reserve_exact(head.headers.len())
            .map_err(|_| Fault::new("Could not reserve network Response headers."))?;
        for (name, value) in &head.headers {
            if name.eq_ignore_ascii_case("set-cookie") || name.eq_ignore_ascii_case("set-cookie2") {
                continue;
            }
            fields.push((self.response_copy(name)?, self.response_copy(value)?));
        }
        self.prepare_fetch_values(|runtime| {
            let Value::Object(headers) = runtime.headers_from_converted(fields, Guard::Immutable)?
            else {
                unreachable!()
            };
            let response = runtime.response_new(
                Data {
                    status: head.status,
                    status_text,
                    headers,
                    body,
                    url,
                    kind: match head.kind {
                        crate::http::script_request::ScriptResponseKind::Basic => "basic",
                        crate::http::script_request::ScriptResponseKind::Cors => "cors",
                        crate::http::script_request::ScriptResponseKind::Opaque => "opaque",
                        crate::http::script_request::ScriptResponseKind::OpaqueRedirect => "opaqueredirect",
                    },
                    redirected: head.redirected,
                },
                0,
            )?;
            runtime.push_transient_value(&response)?;
            Ok(response)
        })
    }

    pub(super) fn prepare_rooted_data_response(
        &mut self,
        parsed: super::request_api::fetch_data_url::Parsed,
    ) -> Result<Value, Fault> {
        self.ensure_global_intrinsics("Headers")?;
        self.ensure_global_intrinsics("Response")?;
        let body_storage = parsed.body.capacity();
        self.prepare_fetch_values(|runtime| {
            let Value::Object(headers) = runtime.headers_from_converted(
                vec![("content-type".into(), parsed.content_type)], Guard::Immutable,
            )? else { unreachable!() };
            let response = runtime.response_new(Data {
                status: 200,
                status_text: "OK".into(),
                headers,
                body: BufferedBody::from_backing(Some(std::rc::Rc::new(parsed.body))),
                url: parsed.url,
                kind: "basic",
                redirected: false,
            }, body_storage)?;
            runtime.push_transient_value(&response)?;
            Ok(response)
        })
    }

    pub(super) fn response_construct(
        &mut self,
        args: &[Value],
        new_target: Option<usize>,
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let value = self.copy_value(args.first().unwrap_or(&Value::Null))?;
        let input = self.fetch_body_input(value, host)?;
        let held = if let Input::Text(text) = &input {
            text.capacity()
        } else {
            0
        };
        let init = self.copy_value(args.get(1).unwrap_or(&Value::Undefined))?;
        let (init, prototype, body, kind, storage) = self.headers_hold(held, |runtime| {
            let init = runtime.response_init(&init, host)?;
            let init_storage = headers_api::bytes(&init.headers)?.saturating_add(init.status_text.capacity());
            let (prototype, body, kind, storage) = runtime.headers_hold(init_storage, |runtime| {
                let prototype = runtime.deferred_instance_prototype(new_target, "Response", |realm| {
                    realm.response_roots.prototype.map(Ordinary::Object)
                }, host)?;
                runtime.ensure_global_intrinsics("Headers")?;
                let (body, kind, storage) = runtime.fetch_body_extract(input, host)?;
                Ok((prototype, body, kind, storage))
            })?;
            Ok((init, prototype, body, kind, storage))
        })?;
        let result = self.response_finish(init, body, kind, storage)?;
        if let (Value::Object(id), Some(prototype)) = (&result, prototype) {
            self.objects[*id].prototype = Some(prototype);
        }
        Ok(result)
    }
    fn response_id(&self, value: &Value) -> Result<usize, Fault> {
        if let Value::Object(id) = value {
            if self.object(*id)?.response.is_some() {
                return Ok(*id);
            }
        }
        Err(type_error(
            "Response operation has an incompatible receiver.",
        ))
    }
    fn response_clone(&mut self, id: usize) -> Result<Value, Fault> {
        if self.fetch_body_unusable(Owner::Response(id)) {
            return Err(type_error("Response body is disturbed or locked."));
        }
        let realm = self.objects[id].realm;
        let download = self.objects[id].response.as_ref().unwrap().body.live()
            .map(|branch| branch.download.clone());
        let clone = self.with_intrinsic_realm(realm, |runtime| {
            let data = runtime.objects[id].response.as_ref().unwrap();
            let status = data.status;
            let body = if let Some(branch) = data.body.live() {
                BufferedBody::from_download(branch.download.clone())
            } else {
                BufferedBody::from_backing(data.body.backing().cloned())
            };
            let kind = data.kind;
            let redirected = data.redirected;
            let headers = data.headers;
            let text = runtime.response_field_text(id, false)?;
            let url = runtime.response_field_text(id, true)?;
            let Value::Object(headers) = runtime.headers_clone_native(headers)? else {
                unreachable!()
            };
            runtime.response_new(
                Data {
                    status,
                    status_text: text,
                    headers,
                    body,
                    url,
                    kind,
                    redirected,
                },
                0,
            )
        })?;
        if let Some(download) = download {
            download.attach_branch();
        }
        self.tee_buffered_body(Owner::Response(id));
        Ok(clone)
    }
    fn response_consume(
        &mut self,
        this: Value,
        kind: &str,
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let id = self.response_id(&this)?;
        if self.fetch_body_unusable(Owner::Response(id)) {
            return Err(type_error("Response body is disturbed or locked."));
        }
        let data = self.objects[id].response.as_mut().unwrap();
        let body = data.body.fully_read();
        self.fetch_body_consume(body, self.objects[id].realm, kind, host)
    }

    fn response_body_value(
        &mut self, this: &Value, kind: BodyValueKind, host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let id = match self.response_id(this) {
            Ok(id) => id,
            Err(error) => return self.rejected_native_operation(error),
        };
        if self.fetch_body_unusable(Owner::Response(id)) {
            return self.rejected_native_operation(type_error("Response body is disturbed or locked."));
        }
        let data = self.objects[id].response.as_ref().unwrap();
        let headers = data.headers;
        if let Some(branch) = data.body.live() {
            let receiving = matches!(branch.download.snapshot().0, super::fetch_network::DownloadState::Receiving);
            let realm = self.objects[id].realm;
            self.with_intrinsic_realm(realm, |runtime| runtime.ensure_global_intrinsics(kind.intrinsic()))?;
            if receiving {
                return self.start_live_body_operation(id,
                    super::fetch_network::WaitKind::Consume(super::fetch_network::Consumption::Native(kind)), host);
            }
            return self.queue_fetch_body_read(Owner::Response(id), headers, kind, true);
        }
        self.take_buffered_body_value(Owner::Response(id), headers, kind, host)
    }
    fn immutable_empty_response(
        &mut self,
        status: u16,
        kind: &'static str,
        location: Option<String>,
    ) -> Result<Value, Fault> {
        self.ensure_global_intrinsics("Headers")?;
        self.ensure_global_intrinsics("Response")?;
        self.prepare_fetch_values(|runtime| {
            let fields = location.map_or_else(Vec::new, |location| vec![("location".into(), location)]);
            let Value::Object(headers) = runtime.headers_from_converted(fields, Guard::Immutable)? else {
                unreachable!()
            };
            runtime.response_new(
                Data {
                    status,
                    status_text: String::new(),
                    headers,
                    body: BufferedBody::from_backing(None),
                    url: String::new(),
                    kind,
                    redirected: false,
                },
                0,
            )
        })
    }

    fn response_redirect(&mut self, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        self.check_native_call_stack("Response.redirect")?;
        self.call_depth += 1;
        let result = (|| {
            let input = args.first().ok_or_else(|| type_error("Response.redirect requires a URL."))?;
            let raw = self.url_string(input, host)?;
            let status = self.headers_hold(raw.capacity(), |runtime| {
                let status = runtime.copy_value(args.get(1).unwrap_or(&Value::Undefined))?;
                runtime.response_status(status, 302, host)
            })?;

            // The active realm owns the settings. Keep the initiating Window as
            // the caller for the existing host checks on borrowed functions.
            let owner = self.browser_global.map(|(owner, _)| owner)
                .ok_or_else(|| Fault::new("Response.redirect requires an active browser settings object."))?;
            host.native_operation_caller(self.native_access_caller.unwrap_or(Some(owner)));
            let (base, _) = host.fetch_request_environment(owner).map_err(Fault::new)?;
            let url = self.parse_settings_url(&raw, &base)?;
            if !matches!(status, 301 | 302 | 303 | 307 | 308) {
                return Err(Fault::exception("RangeError", "Response.redirect requires a redirect status."));
            }
            // The existing HTTP(S) serializer emits ASCII, which is already
            // the isomorphic encoding required by the native header list.
            let location = self.serialize_settings_url(&url)?;
            self.immutable_empty_response(status, "default", Some(location))
        })();
        self.call_depth -= 1;
        result
    }

    pub(super) fn response_builtin(
        &mut self,
        operation: Op,
        args: &[Value],
        this: Value,
        host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        match operation {
            Op::Constructor => Err(type_error("Response requires new.")),
            Op::Error => self.immutable_empty_response(0, "error", None),
            Op::Redirect => self.response_redirect(args, host),
            Op::Json => {
                if args.is_empty() {
                    return Err(type_error("Response.json requires a data argument."));
                }
                let init = self.copy_value(args.get(1).unwrap_or(&Value::Undefined))?;
                let init = self.response_init(&init, host)?;
                let held = headers_api::bytes(&init.headers)?
                    .checked_add(init.status_text.capacity())
                    .ok_or_else(|| Fault::new("Response init scratch overflow."))?;
                let (body, storage) = self.headers_hold(held, |runtime| {
                    runtime.ensure_global_intrinsics("Headers")?;
                    let value = runtime.json_stringify(&args[..1], host)?;
                    let Value::String(text) = value else {
                        return Err(type_error("Response JSON data is not serializable."));
                    };
                    let (body, _, storage) = runtime.fetch_body_extract(Input::Text(text), host)?;
                    Ok((body, storage))
                })?;
                self.response_finish(init, body, Some("application/json".into()), storage)
            }
            Op::ReadValue(kind) => self.response_body_value(&this, kind, host),
            Op::Consume(kind) => {
                if let Ok(id) = self.response_id(&this) {
                    if self.objects[id].response.as_ref().unwrap().body.live().is_some()
                        && !self.fetch_body_unusable(Owner::Response(id))
                    {
                        return self.start_live_body_operation(id,
                            super::fetch_network::WaitKind::Consume(super::fetch_network::Consumption::Regular(kind)), host);
                    }
                }
                let result = self.response_consume(this, kind, host);
                self.resolved_native_operation(result, host)
            }
            Op::Clone => {
                let id = self.response_id(&this)?;
                self.response_clone(id)
            }
            Op::Get(name) => {
                let id = self.response_id(&this)?;
                let data = self.objects[id].response.as_ref().unwrap();
                match name {
                    "status" => Ok(Value::Number(f64::from(data.status))),
                    "ok" => Ok(Value::Bool((200..=299).contains(&data.status))),
                    "redirected" => Ok(Value::Bool(data.redirected)),
                    "bodyUsed" => Ok(Value::Bool(data.body.disturbed())),
                    "headers" => Ok(Value::Object(data.headers)),
                    "type" => {
                        let kind = data.kind;
                        self.checked_value(Value::String(kind.into()))
                    }
                    "body" => self.get_fetch_body_stream(Owner::Response(id)),
                    "url" | "statusText" => {
                        let text = self.response_field_text(id, name == "url")?;
                        self.checked_value(Value::String(text))
                    }
                    _ => unreachable!(),
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "response_api_tests.rs"]
mod tests;
