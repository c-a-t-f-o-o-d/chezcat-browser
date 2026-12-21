//! Bounded native raw HMAC key handling for secure SubtleCrypto operations.
//! Secret material is an internal object slot, never an ordinary JS property.
use super::{Builtin, Declaration, Fault, Function, Host, NativeGetter, Ordinary, Runtime, Value, SUBTLE_CRYPTO_HANDLE};

#[derive(Clone, Copy, Eq, PartialEq)]
enum Hash { Sha256, Sha384, Sha512 }
impl Hash {
    fn name(self) -> &'static str {
        match self { Self::Sha256 => "SHA-256", Self::Sha384 => "SHA-384", Self::Sha512 => "SHA-512" }
    }
    fn block(self) -> usize { if self == Self::Sha256 { 64 } else { 128 } }
    fn from_name(name: &str) -> Option<Self> {
        if name.eq_ignore_ascii_case("SHA-256") { Some(Self::Sha256) }
        else if name.eq_ignore_ascii_case("SHA-384") { Some(Self::Sha384) }
        else if name.eq_ignore_ascii_case("SHA-512") { Some(Self::Sha512) }
        else { None }
    }
}

pub(super) struct Key {
    bytes: Vec<u8>,
    hash: Hash,
    usages: u8,
    length_bits: usize,
    extractable: bool,
}

#[derive(Clone, Copy)]
pub(super) enum Field { Type, Extractable, Algorithm, Usages }
impl Drop for Key {
    fn drop(&mut self) {
        for byte in &mut self.bytes { unsafe { std::ptr::write_volatile(byte, 0) }; }
        std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
    }
}

struct Pad([u8; 128]);
impl Drop for Pad {
    fn drop(&mut self) {
        for byte in &mut self.0 { unsafe { std::ptr::write_volatile(byte, 0) }; }
        std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
    }
}

fn hmac(hash: Hash, key: &[u8], data: &[u8]) -> Vec<u8> {
    if hash == Hash::Sha256 { return crate::crypto_hash::hmac_sha256(key, data).to_vec(); }
    let mut base = Pad([0; 128]);
    if key.len() > hash.block() {
        let mut digest = Pad([0; 128]);
        let length = if hash == Hash::Sha384 {
            digest.0[..48].copy_from_slice(&crate::crypto_sha512::sha384(key)); 48
        } else {
            digest.0[..64].copy_from_slice(&crate::crypto_sha512::sha512(key)); 64
        };
        base.0[..length].copy_from_slice(&digest.0[..length]);
    } else { base.0[..key.len()].copy_from_slice(key); }
    let mut inner = Pad([0; 128]);
    let mut outer = Pad([0; 128]);
    for i in 0..128 { inner.0[i] = base.0[i] ^ 0x36; outer.0[i] = base.0[i] ^ 0x5c; }
    if hash == Hash::Sha384 {
        let mut digest = Pad([0; 128]);
        digest.0[..48].copy_from_slice(&crate::crypto_sha512::sha384_prefixed(&inner.0, data));
        crate::crypto_sha512::sha384_prefixed(&outer.0, &digest.0[..48]).to_vec()
    } else {
        let mut digest = Pad([0; 128]);
        digest.0[..64].copy_from_slice(&crate::crypto_sha512::sha512_prefixed(&inner.0, data));
        crate::crypto_sha512::sha512_prefixed(&outer.0, &digest.0[..64]).to_vec()
    }
}

impl Runtime {
    pub(crate) fn set_crypto_key_interface(&mut self, window: u32, expose: bool) -> Result<(), String> {
        // A saved constructor can survive a document-context relocation, but
        // the global interface must disappear outside secure contexts.
        if !expose {
            if let Some(binding) = self.environment_mut(self.global_environment).bindings.remove("CryptoKey") {
                self.bindings -= 1;
                self.value_bytes -= binding.value.as_ref().map_or(0, Value::bytes);
                self.global_attributes.remove("CryptoKey");
            }
            return Ok(());
        }
        if self.crypto_key_constructor.is_none() {
            let marker = self.inhibit_transient_collection_for("crypto-key-interface");
            let result = (|| {
                let allocation = self.allocate_host_function_with_length(window, "CryptoKey", 0).map_err(Fault::new)?;
                if let Some(Function::Host { constructible, illegal_interface_constructor, .. }) =
                    self.functions.get_mut(allocation.id) {
                    *constructible = true;
                    *illegal_interface_constructor = true;
                }
                let constructor = Value::Function(allocation.id);
                let prototype = self.new_object(None)?;
                self.store_property(prototype, "constructor".into(), constructor.clone(), Some((false, true, true)))?;
                self.store_property(self.function_properties[allocation.id], "prototype".into(),
                    Value::Object(prototype), Some((false, false, false)))?;
                self.store_symbol_property(prototype, self.symbol_to_string_tag.unwrap(),
                    Value::String("CryptoKey".into()), Some((false, false, true)))?;
                for (name, field) in [
                    ("type", Field::Type), ("extractable", Field::Extractable),
                    ("algorithm", Field::Algorithm), ("usages", Field::Usages),
                ] {
                    self.native_accessor(prototype, name, Builtin::CryptoKey(field), NativeGetter::CryptoKey(field))?;
                    self.objects[prototype].properties.get_mut(name).unwrap().enumerable = true;
                }
                self.native_constructor_prototypes.insert((window, "CryptoKey"), prototype);
                self.crypto_key_constructor = Some(allocation.id);
                Ok::<(), Fault>(())
            })();
            self.restore_transient_marker(marker);
            result.map_err(Fault::display)?;
        }
        if !self.environment(self.global_environment).bindings.contains_key("CryptoKey") {
            let constructor = Value::Function(self.crypto_key_constructor.unwrap());
            self.put_binding(self.global_environment, "CryptoKey".into(), Some(constructor),
                Declaration::Var, false).map_err(Fault::display)?;
            self.global_attributes.insert("CryptoKey".into(), (false, true, true));
        }
        Ok(())
    }

    pub(super) fn crypto_key_getter(&mut self, field: Field, receiver: Value) -> Result<Value, Fault> {
        self.step()?;
        let Value::Object(id) = receiver else {
            return Err(Fault::exception("TypeError", "CryptoKey getter has an incompatible receiver."));
        };
        let key = self.object(id)?.crypto_key.as_ref().ok_or_else(|| {
            Fault::exception("TypeError", "CryptoKey getter has an incompatible receiver.")
        })?;
        let (hash, usages, length_bits, extractable) =
            (key.hash, key.usages, key.length_bits, key.extractable);
        match field {
            Field::Type => self.checked_value(Value::String("secret".into())),
            Field::Extractable => Ok(Value::Bool(extractable)),
            Field::Algorithm => {
                let marker = self.inhibit_transient_collection_for("crypto-key-algorithm-getter");
                let result = (|| {
                    let algorithm = self.new_object(None)?;
                    let hash_object = self.new_object(None)?;
                    self.store_property(hash_object, "name".into(), Value::String(hash.name().into()), Some((true, true, true)))?;
                    self.store_property(algorithm, "name".into(), Value::String("HMAC".into()), Some((true, true, true)))?;
                    self.store_property(algorithm, "hash".into(), Value::Object(hash_object), Some((true, true, true)))?;
                    self.store_property(algorithm, "length".into(), Value::Number(length_bits as f64), Some((true, true, true)))?;
                    Ok(Value::Object(algorithm))
                })();
                self.restore_transient_marker(marker);
                result
            }
            Field::Usages => {
                let mut values = Vec::new();
                if usages & 1 != 0 { values.push(Value::String("sign".into())); }
                if usages & 2 != 0 { values.push(Value::String("verify".into())); }
                self.array_from_values(&values)
            }
        }
    }

    fn hmac_text(&mut self, value: Value, host: &mut dyn Host) -> Result<String, Fault> {
        self.primitive_with_hint(value, true, host)?.script_text()
    }
    fn hmac_algorithm_name(&mut self, value: &Value, host: &mut dyn Host) -> Result<String, Fault> {
        let value = if let Value::Object(id) = value {
            self.get_property_with_host(*id, "name", host)?
        } else { self.copy_value(value)? };
        self.hmac_text(value, host)
    }
    fn hmac_error(&mut self, name: &'static str, message: &str) -> Result<Value, Fault> {
        Err(Fault::thrown(self.native_dom_exception(name, message)?))
    }
    fn hmac_secure(&mut self, method: &str, args: &[Value], host: &mut dyn Host) -> Result<(), Fault> {
        self.validate_native_access(SUBTLE_CRYPTO_HANDLE, host)?;
        if let Err((kind, message)) = host.validate_call(SUBTLE_CRYPTO_HANDLE, method, args) {
            return Err(if kind == "SecurityError" {
                Fault::thrown(self.native_dom_exception(kind, &message)?)
            } else { Fault::exception(kind, message) });
        }
        Ok(())
    }
    fn hmac_usages(&mut self, value: &Value, host: &mut dyn Host) -> Result<u8, Fault> {
        if !matches!(value, Value::Object(_) | Value::Function(_) | Value::Host(_)) {
            return Err(Fault::exception("TypeError", "Key usages must be iterable."));
        }
        let source = self.copy_value(value)?;
        let method = self.iterator_method(&source, host)?
            .ok_or_else(|| Fault::exception("TypeError", "Key usages must be iterable."))?;
        let mut iterator = self.iterator_from_method(source, method, host)?;
        let mut bits = 0u8;
        while let Some(value) = self.iterator_next(&mut iterator, host)? {
            if bits == 3 {
                let error = self.native_dom_exception("SyntaxError", "HMAC only permits sign and verify usages.")?;
                return self.iterator_close(&mut iterator, Err(Fault::thrown(error)), host);
            }
            let entry = match self.hmac_text(value, host) {
                Ok(entry) => entry,
                Err(error) => return self.iterator_close(&mut iterator, Err(error), host),
            };
            let bit = match entry.as_str() { "sign" => 1, "verify" => 2, _ => {
                let error = self.native_dom_exception("SyntaxError", "Unsupported HMAC key usage.")?;
                return self.iterator_close(&mut iterator, Err(Fault::thrown(error)), host);
            }};
            if bits & bit != 0 {
                let error = self.native_dom_exception("SyntaxError", "Duplicate HMAC key usage.")?;
                return self.iterator_close(&mut iterator, Err(Fault::thrown(error)), host);
            }
            bits |= bit;
        }
        if bits == 0 { return self.hmac_error("SyntaxError", "An HMAC key needs a usage.").map(|_| 0); }
        Ok(bits)
    }
    fn hmac_import(&mut self, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        self.hmac_secure("importKey", args, host)?;
        let format_value = self.copy_value(&args[0])?;
        let format = self.hmac_text(format_value, host)?;
        // BufferSource conversion precedes author-controlled algorithm getters.
        // Keep this copy in a wiping owner until the key is published or refused.
        let range = self.binary_source_range(&args[1])?;
        if self.buffer_is_detached(range.0) { return Err(Fault::exception("TypeError", "HMAC key bytes are detached.")); }
        if self.value_bytes.checked_add(range.2).is_none_or(|total| total > self.limits.heap.retained_values) {
            return Err(Fault::new("Retained value limit reached importing HMAC key."));
        }
        self.work(range.2)?;
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(range.2).map_err(|_| Fault::new("Unable to reserve bounded HMAC key."))?;
        bytes.extend_from_slice(self.binary_source_bytes(range)?);
        let mut key = Key { bytes, hash: Hash::Sha256, usages: 0, length_bits: 0, extractable: false };
        let name = self.hmac_algorithm_name(&args[2], host)?;
        let Value::Object(algorithm_id) = args[2] else {
            return self.hmac_error("SyntaxError", "HMAC import requires a hash algorithm.");
        };
        let hash_value = self.get_property_with_host(algorithm_id, "hash", host)?;
        let hash_name = self.hmac_algorithm_name(&hash_value, host)?;
        let length_value = self.get_property_with_host(algorithm_id, "length", host)?;
        let requested_length = if matches!(length_value, Value::Undefined) { None } else {
            let primitive = self.primitive_with_hint(length_value, false, host)?;
            let number = primitive.script_number()?;
            if !number.is_finite() || number < 0.0 || number > u32::MAX as f64 {
                return Err(Fault::exception("TypeError", "HMAC length is outside unsigned long range."));
            }
            Some(number.trunc() as usize)
        };
        let extractable = args[3].truthy();
        let usages = self.hmac_usages(&args[4], host)?;
        self.hmac_secure("importKey", args, host)?;
        if format != "raw" { return self.hmac_error("NotSupportedError", "Only raw HMAC keys are supported."); }
        if !name.eq_ignore_ascii_case("HMAC") { return self.hmac_error("NotSupportedError", "Only HMAC key import is supported."); }
        let Some(hash) = Hash::from_name(&hash_name) else {
            return self.hmac_error("NotSupportedError", "HMAC hash is not supported.");
        };
        if key.bytes.is_empty() { return self.hmac_error("DataError", "An HMAC key cannot be empty."); }
        let actual_bits = key.bytes.len().checked_mul(8).ok_or_else(|| Fault::new("HMAC key length overflow."))?;
        let length_bits = requested_length.unwrap_or(actual_bits);
        if length_bits == 0 || length_bits > u32::MAX as usize || length_bits > actual_bits
            || length_bits <= actual_bits.saturating_sub(8)
        {
            return self.hmac_error("DataError", "Invalid HMAC key bit length.");
        }
        if length_bits % 8 != 0 {
            *key.bytes.last_mut().unwrap() &= 0xff << (8 - length_bits % 8);
        }
        key.hash = hash;
        key.usages = usages;
        key.length_bits = length_bits;
        key.extractable = extractable;
        self.hmac_publish_key(key)
    }

    fn hmac_publish_key(&mut self, key: Key) -> Result<Value, Fault> {
        if self.value_bytes.checked_add(key.bytes.capacity()).is_none_or(|total| total > self.limits.heap.retained_values) {
            return Err(Fault::new("Retained value limit reached creating HMAC key."));
        }
        // The key object is unpublished until Promise settlement.
        // Do not let pressure-driven plain-object retirement recycle their IDs.
        let marker = self.inhibit_transient_collection_for("crypto-key-construction");
        let result = (|| {
            let id = self.new_object(None)?;
            let prototype = *self.native_constructor_prototypes.get(&(self.browser_global.ok_or_else(|| Fault::new("Browser global unavailable."))?.0, "CryptoKey"))
                .ok_or_else(|| Fault::new("CryptoKey interface unavailable."))?;
            self.objects[id].prototype = Some(Ordinary::Object(prototype));
            if self.value_bytes.checked_add(key.bytes.capacity()).is_none_or(|total| total > self.limits.heap.retained_values) {
                return Err(Fault::new("Retained value limit reached importing HMAC key."));
            }
            self.value_bytes += key.bytes.capacity();
            self.objects[id].crypto_key = Some(key);
            Ok(Value::Object(id))
        })();
        self.restore_transient_marker(marker);
        result
    }
    fn hmac_generate(&mut self, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        self.hmac_secure("generateKey", args, host)?;
        let name = self.hmac_algorithm_name(&args[0], host)?;
        let Value::Object(algorithm_id) = args[0] else {
            return self.hmac_error("SyntaxError", "HMAC generation requires a hash algorithm.");
        };
        let hash_value = self.get_property_with_host(algorithm_id, "hash", host)?;
        let hash_name = self.hmac_algorithm_name(&hash_value, host)?;
        let length_value = self.get_property_with_host(algorithm_id, "length", host)?;
        let requested_length = if matches!(length_value, Value::Undefined) { None } else {
            let primitive = self.primitive_with_hint(length_value, false, host)?;
            let number = primitive.script_number()?;
            if !number.is_finite() || number < 0.0 || number > u32::MAX as f64 {
                return Err(Fault::exception("TypeError", "HMAC length is outside unsigned long range."));
            }
            Some(number.trunc() as usize)
        };
        let extractable = args[1].truthy();
        let usages = self.hmac_usages(&args[2], host)?;
        self.hmac_secure("generateKey", args, host)?;
        if !name.eq_ignore_ascii_case("HMAC") { return self.hmac_error("NotSupportedError", "Only HMAC key generation is supported."); }
        let Some(hash) = Hash::from_name(&hash_name) else {
            return self.hmac_error("NotSupportedError", "HMAC hash is not supported.");
        };
        let length_bits = requested_length.unwrap_or(hash.block() * 8);
        if length_bits == 0 {
            return self.hmac_error("OperationError", "Generated HMAC key length must be positive.");
        }
        let byte_length = length_bits.checked_add(7).ok_or_else(|| Fault::new("HMAC key length overflow."))? / 8;
        if self.value_bytes.checked_add(byte_length).is_none_or(|total| total > self.limits.heap.retained_values) {
            return Err(Fault::new("Retained value limit reached generating HMAC key."));
        }
        self.work(byte_length)?;
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(byte_length).map_err(|_| Fault::new("Unable to reserve bounded HMAC key."))?;
        bytes.resize(byte_length, 0);
        let mut key = Key { bytes, hash, usages, length_bits, extractable };
        crate::random::fill(&mut key.bytes).map_err(Fault::new)?;
        if length_bits % 8 != 0 { *key.bytes.last_mut().unwrap() &= 0xff << (8 - length_bits % 8); }
        self.hmac_publish_key(key)
    }

    fn hmac_export(&mut self, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        self.hmac_secure("exportKey", args, host)?;
        let format_value = self.copy_value(&args[0])?;
        let format = self.hmac_text(format_value, host)?;
        self.hmac_secure("exportKey", args, host)?;
        if format != "raw" { return self.hmac_error("NotSupportedError", "Only raw HMAC key export is supported."); }
        let Value::Object(id) = args[1] else {
            return Err(Fault::exception("TypeError", "A genuine HMAC CryptoKey is required."));
        };
        let Some(key) = self.object(id)?.crypto_key.as_ref() else {
            return Err(Fault::exception("TypeError", "A genuine HMAC CryptoKey is required."));
        };
        if !key.extractable {
            return self.hmac_error("InvalidAccessError", "HMAC key is not extractable.");
        }
        let length = key.bytes.len();
        let marker = self.inhibit_transient_collection_for("crypto-key-export");
        let result = (|| {
            let output = self.new_buffer(length)?;
            for index in 0..length {
                let byte = self.object(id)?.crypto_key.as_ref().ok_or_else(|| Fault::new("HMAC key retired during export."))?.bytes[index];
                self.buffer_bytes_mut(output)?[index] = byte;
            }
            Ok(Value::Object(output))
        })();
        self.restore_transient_marker(marker);
        result
    }

    fn hmac_sign_verify(&mut self, method: &str, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        let name = self.hmac_algorithm_name(&args[0], host)?;
        self.hmac_secure(method, args, host)?;
        if !name.eq_ignore_ascii_case("HMAC") { return self.hmac_error("NotSupportedError", "Only HMAC signing is supported."); }
        let Value::Object(id) = args[1] else { return Err(Fault::exception("TypeError", "A genuine HMAC CryptoKey is required.")); };
        let Some(key) = self.object(id)?.crypto_key.as_ref() else {
            return Err(Fault::exception("TypeError", "A genuine HMAC CryptoKey is required."));
        };
        let required = if method == "sign" { 1 } else { 2 };
        if key.usages & required == 0 { return self.hmac_error("InvalidAccessError", "HMAC key usage is not permitted."); }
        let hash = key.hash;
        let data_index = if method == "sign" { 2 } else { 3 };
        let data = self.binary_source_range(&args[data_index])?;
        if self.buffer_is_detached(data.0) { return Err(Fault::exception("TypeError", "HMAC data is detached.")); }
        let signature = if method == "verify" {
            let range = self.binary_source_range(&args[2])?;
            if self.buffer_is_detached(range.0) { return Err(Fault::exception("TypeError", "HMAC signature is detached.")); }
            Some(range)
        } else { None };
        self.work(data.2.saturating_mul(2).saturating_add(signature.map_or(0, |r| r.2)))?;
        let tag = hmac(hash, &self.object(id)?.crypto_key.as_ref().unwrap().bytes, self.binary_source_bytes(data)?);
        if let Some(range) = signature {
            let supplied = self.binary_source_bytes(range)?;
            let mut difference = supplied.len() ^ tag.len();
            for (index, expected) in tag.iter().enumerate() {
                difference |= usize::from(*expected ^ supplied.get(index).copied().unwrap_or(0));
            }
            return Ok(Value::Bool(difference == 0));
        }
        let output = self.new_buffer(tag.len())?;
        self.buffer_bytes_mut(output)?.copy_from_slice(&tag);
        Ok(Value::Object(output))
    }
    pub(super) fn crypto_subtle_hmac(&mut self, method: &str, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        let result = match method {
            "importKey" => self.hmac_import(args, host),
            "generateKey" => self.hmac_generate(args, host),
            "exportKey" => self.hmac_export(args, host),
            "sign" | "verify" => self.hmac_sign_verify(method, args, host),
            _ => unreachable!(),
        };
        let marker = self.inhibit_transient_collection_for("crypto-key-promise");
        let promise = self.promise_from_native_result(result);
        self.restore_transient_marker(marker);
        promise
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    #[test]
    fn published_rfc4231_hmac_sha2_case_one() {
        let key = [11u8; 20];
        let message = b"Hi There";
        for (hash, expected) in [
            (Hash::Sha256, "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"),
            (Hash::Sha384, "afd03944d84895626b0825f4ab46907f15f9dadbe4101ec682aa034c7cebc59cfaea9ea9076ede7f4af152e8b2fa9cb6"),
            (Hash::Sha512, "87aa7cdea5ef619d4ff0b4241a1d6cb02379f4e2ce4ec2787ad0b30545e17cdedaa833b7d6b8a702038b274eaea3f4e4be9d914eeb61f1702e696c203a126854"),
        ] {
            assert_eq!(hex(&hmac(hash, &key, message)), expected);
        }
    }
}
