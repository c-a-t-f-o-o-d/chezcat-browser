//! Private ordinary-object Proxy identity. Public algorithms live separately;
//! no author property or visible prototype supplies these checked record edges.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ProxyData {
    Live { target: usize, handler: usize },
    Revoked,
}

impl Runtime {
    fn ordinary_proxy_endpoint(&self, value: &Value) -> Result<usize, Fault> {
        if matches!(value, Value::Function(_) | Value::Host(_)) {
            return Err(Fault::new("Callable and native Proxy targets or handlers are not implemented."));
        }
        let Value::Object(id) = value else {
            return Err(Fault::exception(
                "TypeError",
                "Proxy requires an object target and handler.",
            ));
        };
        let object = self.object(*id)?;
        // Class instances, Error instances and prototypes retain ordinary
        // property storage. ErrorData is a brand, not an exotic property method.
        // Native data,
        // indexed/exotic objects and nested proxies need separate algorithms.
        if object.proxy.is_some()
            || object.length.is_some()
            || object.date.is_some()
            || object.url.is_some()
            || object.headers.is_some()
            || object.response.is_some()
            || object.blob.is_some()
            || object.form_data.is_some()
            || object.request.is_some()
            || object.fetch_body_stream.is_some()
            || object.writable_stream.is_some()
            || object.rect.is_some()
            || object.dom_exception.is_some()
            || object.primitive.is_some()
            || object.promise.is_some()
            || object.arguments.is_some()
            || object.binary.is_some()
            || object.collection.is_some()
            || object.iterator.is_some()
            || object.generator.is_some()
            || object.text.is_some()
            || object.regexp.is_some()
        {
            return Err(Fault::new("Proxy targets and handlers with non-ordinary internal storage are not implemented."));
        }
        Ok(*id)
    }

    #[inline(never)]
    pub(super) fn new_ordinary_proxy(
        &mut self,
        target: &Value,
        handler: &Value,
    ) -> Result<Value, Fault> {
        self.step()?;
        let target = self.ordinary_proxy_endpoint(target)?;
        let handler = self.ordinary_proxy_endpoint(handler)?;
        let bytes = std::mem::size_of::<ProxyData>();
        let retained = self
            .value_bytes
            .checked_add(bytes)
            .filter(|&retained| retained <= self.limits.heap.retained_values)
            .ok_or_else(|| {
                Fault::new(format!(
                    "Retained value limit reached ({} bytes).",
                    self.limits.heap.retained_values
                ))
            })?;
        self.work(bytes)?;
        // Reserve before the object ID or retained record becomes observable.
        self.objects
            .try_reserve(1)
            .map_err(|_| Fault::new("Proxy object identity reservation failed."))?;
        let id = self.new_object(None)?;
        // No callbacks or fallible operation follow publication of this record.
        self.objects[id].prototype = None;
        self.objects[id].proxy = Some(ProxyData::Live { target, handler });
        self.value_bytes = retained;
        Ok(Value::Object(id))
    }
}

impl Runtime {
    pub(super) fn proxy_checked_is_array(&self, value: &Value) -> Result<bool, Fault> {
        let Value::Object(id) = value else { return Ok(false); };
        let object = self.object(*id)?;
        match object.proxy {
            Some(ProxyData::Revoked) => Err(Fault::exception("TypeError", "Proxy has been revoked.")),
            Some(ProxyData::Live { target, .. }) => Ok(self.object(target)?.length.is_some()),
            None => Ok(object.length.is_some()),
        }
    }

    pub(super) fn new_revocable_proxy(&mut self, args: &[Value]) -> Result<Value, Fault> {
        let marker = self.hold_from_here();
        let result = (|| {
            for value in args.iter().take(2) { self.push_transient_value(value)?; }
            let proxy = self.new_ordinary_proxy(args.first().unwrap_or(&Value::Undefined), args.get(1).unwrap_or(&Value::Undefined))?;
            let Value::Object(id) = proxy else { unreachable!() };
            let revoke = self.native_function(Builtin::ProxyRevoke(Some(id)), "")?;
            let result = self.new_object(None)?;
            self.store_property(result, "proxy".into(), proxy, Some((true, true, true)))?;
            self.store_property(result, "revoke".into(), revoke, Some((true, true, true)))?;
            Ok(Value::Object(result))
        })();
        self.release_hold(marker);
        result
    }

    pub(super) fn revoke_ordinary_proxy(&mut self, function: usize, proxy: Option<usize>) -> Result<Value, Fault> {
        self.step()?;
        if let Some(proxy) = proxy {
            self.object(proxy)?;
            // Clear the active function's private link first. No callback,
            // allocation or fallible operation follows either state change.
            self.functions[function] = Function::Native(Builtin::ProxyRevoke(None));
            self.objects[proxy].proxy = Some(ProxyData::Revoked);
        }
        Ok(Value::Undefined)
    }
}
