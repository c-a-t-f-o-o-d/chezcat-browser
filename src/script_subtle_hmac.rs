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
    fn output_bytes(self) -> usize { match self { Self::Sha256 => 32, Self::Sha384 => 48, Self::Sha512 => 64 } }
    fn jwk_alg(self) -> &'static str {
        match self { Self::Sha256 => "HS256", Self::Sha384 => "HS384", Self::Sha512 => "HS512" }
    }
    fn from_name(name: &str) -> Option<Self> {
        if name.eq_ignore_ascii_case("SHA-256") { Some(Self::Sha256) }
        else if name.eq_ignore_ascii_case("SHA-384") { Some(Self::Sha384) }
        else if name.eq_ignore_ascii_case("SHA-512") { Some(Self::Sha512) }
        else { None }
    }
}

const BASE64URL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn jwk_digit(byte: u8) -> Option<u8> {
    match byte {
        b'A'..=b'Z' => Some(byte - b'A'),
        b'a'..=b'z' => Some(byte - b'a' + 26),
        b'0'..=b'9' => Some(byte - b'0' + 52),
        b'-' => Some(62),
        b'_' => Some(63),
        _ => None,
    }
}

fn jwk_decode(text: &str) -> Result<Vec<u8>, &'static str> {
    let source = text.as_bytes();
    if source.len() % 4 == 1 || source.iter().any(|byte| jwk_digit(*byte).is_none()) {
        return Err("Invalid unpadded base64url key material.");
    }
    let remainder = source.len() % 4;
    if remainder == 2 && jwk_digit(*source.last().unwrap()).unwrap() & 15 != 0
        || remainder == 3 && jwk_digit(*source.last().unwrap()).unwrap() & 3 != 0
    {
        return Err("Noncanonical base64url key material.");
    }
    let length = (source.len() / 4).checked_mul(3)
        .and_then(|n| n.checked_add(match remainder { 2 => 1, 3 => 2, _ => 0 }))
        .ok_or("JWK key length overflow.")?;
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(length).map_err(|_| "Unable to reserve JWK key bytes.")?;
    for chunk in source.chunks(4) {
        let a = jwk_digit(chunk[0]).unwrap();
        let b = jwk_digit(chunk[1]).unwrap();
        bytes.push(a << 2 | b >> 4);
        if chunk.len() > 2 {
            let c = jwk_digit(chunk[2]).unwrap();
            bytes.push(b << 4 | c >> 2);
            if chunk.len() > 3 {
                bytes.push(c << 6 | jwk_digit(chunk[3]).unwrap());
            }
        }
    }
    Ok(bytes)
}

fn jwk_encode(bytes: &[u8]) -> Result<String, &'static str> {
    let length = (bytes.len() / 3).checked_mul(4)
        .and_then(|n| n.checked_add(match bytes.len() % 3 { 1 => 2, 2 => 3, _ => 0 }))
        .ok_or("JWK text length overflow.")?;
    let mut text = String::new();
    text.try_reserve_exact(length).map_err(|_| "Unable to reserve JWK text.")?;
    for chunk in bytes.chunks(3) {
        let a = chunk[0];
        text.push(BASE64URL[(a >> 2) as usize] as char);
        if chunk.len() == 1 {
            text.push(BASE64URL[((a & 3) << 4) as usize] as char);
            continue;
        }
        let b = chunk[1];
        text.push(BASE64URL[(((a & 3) << 4) | (b >> 4)) as usize] as char);
        if chunk.len() == 2 {
            text.push(BASE64URL[((b & 15) << 2) as usize] as char);
            continue;
        }
        let c = chunk[2];
        text.push(BASE64URL[(((b & 15) << 2) | (c >> 6)) as usize] as char);
        text.push(BASE64URL[(c & 63) as usize] as char);
    }
    Ok(text)
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum KeyAlgorithm { Hmac(Hash), Hkdf, Pbkdf2, AesGcm }

pub(super) struct Key {
    bytes: Vec<u8>,
    algorithm: KeyAlgorithm,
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

struct Sensitive(Vec<u8>);
impl Drop for Sensitive {
    fn drop(&mut self) {
        for byte in &mut self.0 { unsafe { std::ptr::write_volatile(byte, 0) }; }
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
            let marker = self.hold_from_here();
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
            self.release_hold(marker);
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
        let (algorithm_kind, usages, length_bits, extractable) =
            (key.algorithm, key.usages, key.length_bits, key.extractable);
        match field {
            Field::Type => self.checked_value(Value::String("secret".into())),
            Field::Extractable => Ok(Value::Bool(extractable)),
            Field::Algorithm => {
                let marker = self.hold_from_here();
                let result = (|| {
                    let algorithm = self.new_object(None)?;
                    match algorithm_kind {
                        KeyAlgorithm::Hmac(hash) => {
                            let hash_object = self.new_object(None)?;
                            self.store_property(hash_object, "name".into(), Value::String(hash.name().into()), Some((true, true, true)))?;
                            self.store_property(algorithm, "name".into(), Value::String("HMAC".into()), Some((true, true, true)))?;
                            self.store_property(algorithm, "hash".into(), Value::Object(hash_object), Some((true, true, true)))?;
                            self.store_property(algorithm, "length".into(), Value::Number(length_bits as f64), Some((true, true, true)))?;
                        }
                        KeyAlgorithm::Hkdf | KeyAlgorithm::Pbkdf2 => {
                            let name = if algorithm_kind == KeyAlgorithm::Hkdf { "HKDF" } else { "PBKDF2" };
                            self.store_property(algorithm, "name".into(), Value::String(name.into()), Some((true, true, true)))?;
                        }
                        KeyAlgorithm::AesGcm => {
                            self.store_property(algorithm, "name".into(), Value::String("AES-GCM".into()), Some((true, true, true)))?;
                            self.store_property(algorithm, "length".into(), Value::Number(length_bits as f64), Some((true, true, true)))?;
                        }
                    }
                    Ok(Value::Object(algorithm))
                })();
                self.release_hold(marker);
                result
            }
            Field::Usages => {
                let mut values = Vec::new();
                match algorithm_kind {
                    KeyAlgorithm::Hmac(_) => {
                        if usages & 1 != 0 { values.push(Value::String("sign".into())); }
                        if usages & 2 != 0 { values.push(Value::String("verify".into())); }
                    }
                    KeyAlgorithm::Hkdf | KeyAlgorithm::Pbkdf2 => {
                        if usages & 4 != 0 { values.push(Value::String("deriveBits".into())); }
                        if usages & 8 != 0 { values.push(Value::String("deriveKey".into())); }
                    }
                    KeyAlgorithm::AesGcm => {
                        if usages & 16 != 0 { values.push(Value::String("encrypt".into())); }
                        if usages & 32 != 0 { values.push(Value::String("decrypt".into())); }
                        if usages & 64 != 0 { values.push(Value::String("wrapKey".into())); }
                        if usages & 128 != 0 { values.push(Value::String("unwrapKey".into())); }
                    }
                }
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
    fn hkdf_error(&mut self, name: &'static str, message: &str) -> Result<Sensitive, Fault> {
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
    fn kdf_usages(&mut self, value: &Value, host: &mut dyn Host) -> Result<u8, Fault> {
        if !matches!(value, Value::Object(_) | Value::Function(_) | Value::Host(_)) {
            return Err(Fault::exception("TypeError", "KDF key usages must be iterable."));
        }
        let source = self.copy_value(value)?;
        let method = self.iterator_method(&source, host)?
            .ok_or_else(|| Fault::exception("TypeError", "KDF key usages must be iterable."))?;
        let mut iterator = self.iterator_from_method(source, method, host)?;
        let mut bits = 0u8;
        while let Some(value) = self.iterator_next(&mut iterator, host)? {
            let entry = match self.hmac_text(value, host) {
                Ok(entry) => entry,
                Err(error) => return self.iterator_close(&mut iterator, Err(error), host),
            };
            let bit = match entry.as_str() { "deriveBits" => 4, "deriveKey" => 8, _ => 0 };
            if bit == 0 || bits & bit != 0 {
                let error = self.native_dom_exception("SyntaxError", "KDF key usage is invalid or duplicate.")?;
                return self.iterator_close(&mut iterator, Err(Fault::thrown(error)), host);
            }
            bits |= bit;
        }
        if bits == 0 { return self.hmac_error("SyntaxError", "A KDF key needs a usage.").map(|_| 0); }
        Ok(bits)
    }

    fn aes_gcm_usages(&mut self, value: &Value, host: &mut dyn Host) -> Result<u8, Fault> {
        if !matches!(value, Value::Object(_) | Value::Function(_) | Value::Host(_)) {
            return Err(Fault::exception("TypeError", "AES-GCM key usages must be iterable."));
        }
        let source = self.copy_value(value)?;
        let method = self.iterator_method(&source, host)?
            .ok_or_else(|| Fault::exception("TypeError", "AES-GCM key usages must be iterable."))?;
        let mut iterator = self.iterator_from_method(source, method, host)?;
        let mut bits = 0u8;
        while let Some(value) = self.iterator_next(&mut iterator, host)? {
            let entry = match self.hmac_text(value, host) {
                Ok(entry) => entry,
                Err(error) => return self.iterator_close(&mut iterator, Err(error), host),
            };
            let bit = match entry.as_str() { "encrypt" => 16, "decrypt" => 32, "wrapKey" => 64, "unwrapKey" => 128, _ => 0 };
            if bit == 0 || bits & bit != 0 {
                let error = self.native_dom_exception("SyntaxError", "AES-GCM key usage is invalid or duplicate.")?;
                return self.iterator_close(&mut iterator, Err(Fault::thrown(error)), host);
            }
            bits |= bit;
        }
        if bits == 0 { return self.hmac_error("SyntaxError", "An AES-GCM key needs a usage.").map(|_| 0); }
        Ok(bits)
    }

    fn hmac_import(&mut self, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        self.hmac_secure("importKey", args, host)?;
        let format_value = self.copy_value(&args[0])?;
        let format = self.hmac_text(format_value, host)?;
        if format == "jwk" { return self.hmac_import_jwk(args, host); }
        if format != "raw" { return self.hmac_error("NotSupportedError", "Only raw and JWK HMAC keys are supported."); }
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
        let mut key = Key { bytes, algorithm: KeyAlgorithm::Hmac(Hash::Sha256), usages: 0, length_bits: 0, extractable: false };
        let name = self.hmac_algorithm_name(&args[2], host)?;
        if name.eq_ignore_ascii_case("HKDF") || name.eq_ignore_ascii_case("PBKDF2") {
            let extractable = args[3].truthy();
            let usages = self.kdf_usages(&args[4], host)?;
            self.hmac_secure("importKey", args, host)?;
            if extractable { return self.hmac_error("SyntaxError", "KDF input key cannot be extractable."); }
            key.algorithm = if name.eq_ignore_ascii_case("HKDF") { KeyAlgorithm::Hkdf } else { KeyAlgorithm::Pbkdf2 };
            key.usages = usages;
            return self.hmac_publish_key(key);
        }
        if name.eq_ignore_ascii_case("AES-GCM") {
            let extractable = args[3].truthy();
            let usages = self.aes_gcm_usages(&args[4], host)?;
            self.hmac_secure("importKey", args, host)?;
            if !matches!(key.bytes.len(), 16 | 24 | 32) {
                return self.hmac_error("DataError", "AES-GCM raw key must be 128, 192 or 256 bits.");
            }
            key.length_bits = key.bytes.len() * 8;
            key.algorithm = KeyAlgorithm::AesGcm;
            key.usages = usages;
            key.extractable = extractable;
            return self.hmac_publish_key(key);
        }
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
        key.algorithm = KeyAlgorithm::Hmac(hash);
        key.usages = usages;
        key.length_bits = length_bits;
        key.extractable = extractable;
        self.hmac_publish_key(key)
    }

    fn hmac_import_jwk(&mut self, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        let name = self.hmac_algorithm_name(&args[2], host)?;
        if name.eq_ignore_ascii_case("AES-GCM") {
            return self.aes_gcm_import_jwk(args, host);
        }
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
        let Value::Object(jwk_id) = args[1] else {
            return self.hmac_error("DataError", "JWK key data must be an object.");
        };
        let kty = self.get_property_with_host(jwk_id, "kty", host)?;
        let k = self.get_property_with_host(jwk_id, "k", host)?;
        let alg = self.get_property_with_host(jwk_id, "alg", host)?;
        let use_value = self.get_property_with_host(jwk_id, "use", host)?;
        let ops = self.get_property_with_host(jwk_id, "key_ops", host)?;
        let ext = self.get_property_with_host(jwk_id, "ext", host)?;
        let kty = self.hmac_text(kty, host)?;
        let k = self.hmac_text(k, host)?;
        let alg = if matches!(alg, Value::Undefined) { None } else { Some(self.hmac_text(alg, host)?) };
        let use_name = if matches!(use_value, Value::Undefined) { None } else { Some(self.hmac_text(use_value, host)?) };
        let key_ops = if matches!(ops, Value::Undefined) { None } else { Some(self.hmac_jwk_ops(&ops, host)?) };
        self.hmac_secure("importKey", args, host)?;
        if !name.eq_ignore_ascii_case("HMAC") { return self.hmac_error("NotSupportedError", "Only HMAC key import is supported."); }
        let Some(hash) = Hash::from_name(&hash_name) else {
            return self.hmac_error("NotSupportedError", "HMAC hash is not supported.");
        };
        if kty != "oct" { return self.hmac_error("DataError", "HMAC JWK must have oct key type."); }
        if alg.as_deref().is_some_and(|value| value != hash.jwk_alg()) {
            return self.hmac_error("DataError", "HMAC JWK algorithm does not match the requested hash.");
        }
        if use_name.as_deref().is_some_and(|value| value != "sig") {
            return self.hmac_error("DataError", "HMAC JWK use must be sig.");
        }
        if key_ops.is_some_and(|allowed| allowed & usages != usages) {
            return self.hmac_error("DataError", "HMAC JWK key_ops exclude requested usages.");
        }
        if !matches!(ext, Value::Undefined) && !ext.truthy() && extractable {
            return self.hmac_error("DataError", "HMAC JWK ext forbids extractability.");
        }
        let decoded_length = (k.len() / 4).checked_mul(3).and_then(|base|
            base.checked_add(match k.len() % 4 { 2 => 1, 3 => 2, _ => 0 }))
            .ok_or_else(|| Fault::new("JWK key length overflow."))?;
        if self.value_bytes.checked_add(decoded_length).is_none_or(|total| total > self.limits.heap.retained_values) {
            return Err(Fault::new("Retained value limit reached importing HMAC JWK."));
        }
        self.work(k.len())?;
        let bytes = match jwk_decode(&k) {
            Ok(bytes) => bytes,
            Err(message) => return self.hmac_error("DataError", message),
        };
        let mut key = Key { bytes, algorithm: KeyAlgorithm::Hmac(hash), usages, length_bits: 0, extractable };
        if key.bytes.is_empty() { return self.hmac_error("DataError", "An HMAC key cannot be empty."); }
        let actual_bits = key.bytes.len().checked_mul(8).ok_or_else(|| Fault::new("HMAC key length overflow."))?;
        let length_bits = requested_length.unwrap_or(actual_bits);
        if length_bits == 0 || length_bits > u32::MAX as usize || length_bits > actual_bits
            || length_bits <= actual_bits.saturating_sub(8)
        {
            return self.hmac_error("DataError", "Invalid HMAC key bit length.");
        }
        if length_bits % 8 != 0 { *key.bytes.last_mut().unwrap() &= 0xff << (8 - length_bits % 8); }
        key.length_bits = length_bits;
        self.hmac_publish_key(key)
    }

    fn aes_gcm_import_jwk(&mut self, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        let extractable = args[3].truthy();
        let usages = self.aes_gcm_usages(&args[4], host)?;
        let Value::Object(jwk_id) = args[1] else {
            return self.hmac_error("DataError", "AES-GCM JWK key data must be an object.");
        };
        let kty = self.get_property_with_host(jwk_id, "kty", host)?;
        let k = self.get_property_with_host(jwk_id, "k", host)?;
        let alg = self.get_property_with_host(jwk_id, "alg", host)?;
        let use_value = self.get_property_with_host(jwk_id, "use", host)?;
        let ops = self.get_property_with_host(jwk_id, "key_ops", host)?;
        let ext = self.get_property_with_host(jwk_id, "ext", host)?;
        let kty = self.hmac_text(kty, host)?;
        let k = self.hmac_text(k, host)?;
        let alg = if matches!(alg, Value::Undefined) { None } else { Some(self.hmac_text(alg, host)?) };
        let use_name = if matches!(use_value, Value::Undefined) { None } else { Some(self.hmac_text(use_value, host)?) };
        let key_ops = if matches!(ops, Value::Undefined) { None } else { Some(self.aes_gcm_jwk_ops(&ops, host)?) };
        self.hmac_secure("importKey", args, host)?;
        if kty != "oct" { return self.hmac_error("DataError", "AES-GCM JWK must have oct key type."); }
        if use_name.as_deref().is_some_and(|value| value != "enc") {
            return self.hmac_error("DataError", "AES-GCM JWK use must be enc.");
        }
        if key_ops.is_some_and(|allowed| allowed & usages != usages) {
            return self.hmac_error("DataError", "AES-GCM JWK key_ops exclude requested usages.");
        }
        if !matches!(ext, Value::Undefined) && !ext.truthy() && extractable {
            return self.hmac_error("DataError", "AES-GCM JWK ext forbids extractability.");
        }
        let decoded_length = (k.len() / 4).checked_mul(3).and_then(|base|
            base.checked_add(match k.len() % 4 { 2 => 1, 3 => 2, _ => 0 }))
            .ok_or_else(|| Fault::new("JWK key length overflow."))?;
        if self.value_bytes.checked_add(decoded_length).is_none_or(|total| total > self.limits.heap.retained_values) {
            return Err(Fault::new("Retained value limit reached importing AES-GCM JWK."));
        }
        self.work(k.len())?;
        let bytes = match jwk_decode(&k) {
            Ok(bytes) => bytes,
            Err(message) => return self.hmac_error("DataError", message),
        };
        // Enter the wiping key owner before any length or metadata refusal.
        let mut key = Key { bytes, algorithm: KeyAlgorithm::AesGcm, usages, length_bits: 0, extractable };
        key.length_bits = match key.bytes.len() {
            16 => 128,
            24 => 192,
            32 => 256,
            _ => return self.hmac_error("DataError", "AES-GCM JWK key must be 128, 192 or 256 bits."),
        };
        let expected_alg = match key.length_bits { 128 => "A128GCM", 192 => "A192GCM", _ => "A256GCM" };
        if alg.as_deref().is_some_and(|value| value != expected_alg) {
            return self.hmac_error("DataError", "AES-GCM JWK alg does not match key length.");
        }
        self.hmac_publish_key(key)
    }

    fn aes_gcm_jwk_ops(&mut self, value: &Value, host: &mut dyn Host) -> Result<u8, Fault> {
        if !matches!(value, Value::Object(_) | Value::Function(_) | Value::Host(_)) {
            return self.hmac_error("DataError", "AES-GCM JWK key_ops must be a sequence.").map(|_| 0);
        }
        let source = self.copy_value(value)?;
        let method = self.iterator_method(&source, host)?
            .ok_or_else(|| Fault::exception("TypeError", "AES-GCM JWK key_ops must be iterable."))?;
        let mut iterator = self.iterator_from_method(source, method, host)?;
        let mut bits = 0u8;
        while let Some(value) = self.iterator_next(&mut iterator, host)? {
            let entry = match self.hmac_text(value, host) {
                Ok(entry) => entry,
                Err(error) => return self.iterator_close(&mut iterator, Err(error), host),
            };
            let bit = match entry.as_str() { "encrypt" => 16, "decrypt" => 32, "wrapKey" => 64, "unwrapKey" => 128, _ => 0 };
            if bit == 0 || bits & bit != 0 {
                let error = self.native_dom_exception("DataError", "AES-GCM JWK key_ops are invalid or duplicate.")?;
                return self.iterator_close(&mut iterator, Err(Fault::thrown(error)), host);
            }
            bits |= bit;
        }
        Ok(bits)
    }

    fn hmac_jwk_ops(&mut self, value: &Value, host: &mut dyn Host) -> Result<u8, Fault> {
        if !matches!(value, Value::Object(_) | Value::Function(_) | Value::Host(_)) {
            return self.hmac_error("DataError", "HMAC JWK key_ops must be a sequence.").map(|_| 0);
        }
        let source = self.copy_value(value)?;
        let method = self.iterator_method(&source, host)?
            .ok_or_else(|| Fault::exception("TypeError", "HMAC JWK key_ops must be iterable."))?;
        let mut iterator = self.iterator_from_method(source, method, host)?;
        let mut bits = 0u8;
        while let Some(value) = self.iterator_next(&mut iterator, host)? {
            let entry = match self.hmac_text(value, host) {
                Ok(entry) => entry,
                Err(error) => return self.iterator_close(&mut iterator, Err(error), host),
            };
            let bit = match entry.as_str() { "sign" => 1, "verify" => 2, _ => 0 };
            if bit == 0 || bits & bit != 0 {
                let error = self.native_dom_exception("DataError", "HMAC JWK key_ops are invalid or duplicate.")?;
                return self.iterator_close(&mut iterator, Err(Fault::thrown(error)), host);
            }
            bits |= bit;
        }
        Ok(bits)
    }

    fn hmac_publish_key(&mut self, key: Key) -> Result<Value, Fault> {
        if self.value_bytes.checked_add(key.bytes.capacity()).is_none_or(|total| total > self.limits.heap.retained_values) {
            return Err(Fault::new("Retained value limit reached creating HMAC key."));
        }
        // The key object is unpublished until Promise settlement.
        // Do not let pressure-driven plain-object retirement recycle their IDs.
        let marker = self.hold_from_here();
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
        self.release_hold(marker);
        result
    }
    fn hmac_generate(&mut self, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        self.hmac_secure("generateKey", args, host)?;
        let name = self.hmac_algorithm_name(&args[0], host)?;
        if name.eq_ignore_ascii_case("AES-GCM") {
            let Value::Object(algorithm_id) = args[0] else {
                return self.hmac_error("SyntaxError", "AES-GCM generation requires a key length.");
            };
            let length_value = self.get_property_with_host(algorithm_id, "length", host)?;
            let primitive = self.primitive_with_hint(length_value, false, host)?;
            let number = primitive.script_number()?;
            if !number.is_finite() || number < 0.0 || number > u32::MAX as f64 {
                return Err(Fault::exception("TypeError", "AES-GCM length is outside unsigned long range."));
            }
            let length_bits = number.trunc() as usize;
            let extractable = args[1].truthy();
            let usages = self.aes_gcm_usages(&args[2], host)?;
            self.hmac_secure("generateKey", args, host)?;
            if !matches!(length_bits, 128 | 192 | 256) {
                return self.hmac_error("OperationError", "AES-GCM key length must be 128, 192 or 256 bits.");
            }
            let byte_length = length_bits / 8;
            if self.value_bytes.checked_add(byte_length).is_none_or(|total| total > self.limits.heap.retained_values) {
                return Err(Fault::new("Retained value limit reached generating AES-GCM key."));
            }
            self.work(byte_length)?;
            let mut bytes = Vec::new();
            bytes.try_reserve_exact(byte_length).map_err(|_| Fault::new("Unable to reserve bounded AES-GCM key."))?;
            bytes.resize(byte_length, 0);
            let mut key = Key { bytes, algorithm: KeyAlgorithm::AesGcm, usages, length_bits, extractable };
            crate::random::fill(&mut key.bytes).map_err(Fault::new)?;
            return self.hmac_publish_key(key);
        }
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
        let mut key = Key { bytes, algorithm: KeyAlgorithm::Hmac(hash), usages, length_bits, extractable };
        crate::random::fill(&mut key.bytes).map_err(Fault::new)?;
        if length_bits % 8 != 0 { *key.bytes.last_mut().unwrap() &= 0xff << (8 - length_bits % 8); }
        self.hmac_publish_key(key)
    }

    fn hmac_export(&mut self, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        self.hmac_secure("exportKey", args, host)?;
        let format_value = self.copy_value(&args[0])?;
        let format = self.hmac_text(format_value, host)?;
        self.hmac_secure("exportKey", args, host)?;
        if format != "raw" && format != "jwk" {
            return self.hmac_error("NotSupportedError", "Only raw and JWK HMAC key export is supported.");
        }
        let Value::Object(id) = args[1] else {
            return Err(Fault::exception("TypeError", "A genuine HMAC CryptoKey is required."));
        };
        let Some(key) = self.object(id)?.crypto_key.as_ref() else {
            return Err(Fault::exception("TypeError", "A genuine HMAC CryptoKey is required."));
        };
        if !key.extractable {
            return self.hmac_error("InvalidAccessError", "HMAC key is not extractable.");
        }
        if !matches!(key.algorithm, KeyAlgorithm::Hmac(_) | KeyAlgorithm::AesGcm) {
            return self.hmac_error("InvalidAccessError", "HKDF key cannot be exported as HMAC.");
        }
        if format == "jwk" && key.algorithm == KeyAlgorithm::AesGcm {
            return self.aes_gcm_export_jwk(id);
        }
        if format == "jwk" { return self.hmac_export_jwk(id); }
        let length = key.bytes.len();
        let marker = self.hold_from_here();
        let result = (|| {
            self.push_transient_value(&Value::Object(id))?;
            let output = self.new_buffer(length)?;
            for index in 0..length {
                let byte = self.object(id)?.crypto_key.as_ref().ok_or_else(|| Fault::new("HMAC key retired during export."))?.bytes[index];
                self.buffer_bytes_mut(output)?[index] = byte;
            }
            Ok(Value::Object(output))
        })();
        self.release_hold(marker);
        result
    }

    fn aes_gcm_export_jwk(&mut self, id: usize) -> Result<Value, Fault> {
        let key = self.object(id)?.crypto_key.as_ref()
            .ok_or_else(|| Fault::exception("TypeError", "A genuine AES-GCM CryptoKey is required."))?;
        if key.algorithm != KeyAlgorithm::AesGcm {
            return self.hmac_error("InvalidAccessError", "An AES-GCM key is required.");
        }
        let (usages, extractable, length) = (key.usages, key.extractable, key.bytes.len());
        let alg = match length { 16 => "A128GCM", 24 => "A192GCM", 32 => "A256GCM", _ => {
            return self.hmac_error("DataError", "Invalid AES-GCM key length.");
        }};
        self.work(length)?;
        let encoded = jwk_encode(&self.object(id)?.crypto_key.as_ref().unwrap().bytes).map_err(Fault::new)?;
        let marker = self.hold_from_here();
        let result = (|| {
            let object = self.new_object(None)?;
            let mut names = Vec::new();
            if usages & 16 != 0 { names.push(Value::String("encrypt".into())); }
            if usages & 32 != 0 { names.push(Value::String("decrypt".into())); }
            if usages & 64 != 0 { names.push(Value::String("wrapKey".into())); }
            if usages & 128 != 0 { names.push(Value::String("unwrapKey".into())); }
            let ops = self.array_from_values(&names)?;
            self.store_property(object, "kty".into(), Value::String("oct".into()), Some((true, true, true)))?;
            self.store_property(object, "k".into(), Value::String(encoded), Some((true, true, true)))?;
            self.store_property(object, "alg".into(), Value::String(alg.into()), Some((true, true, true)))?;
            self.store_property(object, "key_ops".into(), ops, Some((true, true, true)))?;
            self.store_property(object, "ext".into(), Value::Bool(extractable), Some((true, true, true)))?;
            Ok(Value::Object(object))
        })();
        self.release_hold(marker);
        result
    }

    fn hmac_export_jwk(&mut self, id: usize) -> Result<Value, Fault> {
        let key = self.object(id)?.crypto_key.as_ref().ok_or_else(|| Fault::exception("TypeError", "A genuine HMAC CryptoKey is required."))?;
        let KeyAlgorithm::Hmac(hash) = key.algorithm else { return self.hmac_error("InvalidAccessError", "HKDF key cannot be exported as HMAC."); };
        let (usages, extractable, length) = (key.usages, key.extractable, key.bytes.len());
        self.work(length)?;
        let encoded = jwk_encode(&self.object(id)?.crypto_key.as_ref().unwrap().bytes).map_err(Fault::new)?;
        let marker = self.hold_from_here();
        let result = (|| {
            let object = self.new_object(None)?;
            let mut names = Vec::new();
            if usages & 1 != 0 { names.push(Value::String("sign".into())); }
            if usages & 2 != 0 { names.push(Value::String("verify".into())); }
            let ops = self.array_from_values(&names)?;
            self.store_property(object, "kty".into(), Value::String("oct".into()), Some((true, true, true)))?;
            self.store_property(object, "k".into(), Value::String(encoded), Some((true, true, true)))?;
            self.store_property(object, "alg".into(), Value::String(hash.jwk_alg().into()), Some((true, true, true)))?;
            self.store_property(object, "key_ops".into(), ops, Some((true, true, true)))?;
            self.store_property(object, "ext".into(), Value::Bool(extractable), Some((true, true, true)))?;
            Ok(Value::Object(object))
        })();
        self.release_hold(marker);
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
        let KeyAlgorithm::Hmac(hash) = key.algorithm else { return self.hmac_error("InvalidAccessError", "HKDF key cannot sign or verify."); };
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
    fn hkdf_derive(&mut self, args: &[Value], host: &mut dyn Host, method: &str, requested_bits: Option<usize>) -> Result<Sensitive, Fault> {
        self.hmac_secure(method, args, host)?;
        let name = self.hmac_algorithm_name(&args[0], host)?;
        let Value::Object(algorithm_id) = args[0] else {
            return self.hkdf_error("SyntaxError", "HKDF derivation requires parameters.");
        };
        let hash_value = self.get_property_with_host(algorithm_id, "hash", host)?;
        let hash_name = self.hmac_algorithm_name(&hash_value, host)?;
        let salt_value = self.get_property_with_host(algorithm_id, "salt", host)?;
        let info_value = self.get_property_with_host(algorithm_id, "info", host)?;
        let salt_range = self.binary_source_range(&salt_value)?;
        let info_range = self.binary_source_range(&info_value)?;
        if self.buffer_is_detached(salt_range.0) || self.buffer_is_detached(info_range.0) {
            return Err(Fault::exception("TypeError", "HKDF salt or info is detached."));
        }
        let temporary = salt_range.2.checked_add(info_range.2).ok_or_else(|| Fault::new("HKDF temporary length overflow."))?;
        if self.value_bytes.checked_add(temporary).is_none_or(|total| total > self.limits.heap.retained_values) {
            return Err(Fault::new("Retained value limit reached deriving HKDF bits."));
        }
        self.work(temporary)?;
        let mut salt = Vec::new();
        salt.try_reserve_exact(salt_range.2).map_err(|_| Fault::new("Unable to reserve HKDF salt."))?;
        salt.extend_from_slice(self.binary_source_bytes(salt_range)?);
        let mut info = Vec::new();
        info.try_reserve_exact(info_range.2).map_err(|_| Fault::new("Unable to reserve HKDF info."))?;
        info.extend_from_slice(self.binary_source_bytes(info_range)?);
        let length_bits = if let Some(length_bits) = requested_bits { length_bits } else {
            if matches!(args[2], Value::Null | Value::Undefined) {
                return self.hkdf_error("OperationError", "HKDF output length is required.");
            }
            let length_value = self.copy_value(&args[2])?;
            let primitive = self.primitive_with_hint(length_value, false, host)?;
            let number = primitive.script_number()?;
            if !number.is_finite() || number < 0.0 || number > u32::MAX as f64 {
                return Err(Fault::exception("TypeError", "HKDF output length is outside unsigned long range."));
            }
            number.trunc() as usize
        };
        self.hmac_secure(method, args, host)?;
        if !name.eq_ignore_ascii_case("HKDF") { return self.hkdf_error("NotSupportedError", "Only HKDF bit derivation is supported."); }
        let Some(hash) = Hash::from_name(&hash_name) else {
            return self.hkdf_error("NotSupportedError", "HKDF hash is not supported.");
        };
        if length_bits % 8 != 0 || length_bits > 255 * hash.output_bytes() * 8 {
            return self.hkdf_error("OperationError", "Invalid HKDF output length.");
        }
        let Value::Object(id) = args[1] else { return Err(Fault::exception("TypeError", "A genuine HKDF CryptoKey is required.")); };
        let key = self.object(id)?.crypto_key.as_ref().ok_or_else(|| Fault::exception("TypeError", "A genuine HKDF CryptoKey is required."))?;
        if key.algorithm != KeyAlgorithm::Hkdf || key.usages & if method == "deriveBits" { 4 } else { 8 } == 0 {
            return self.hkdf_error("InvalidAccessError", "HKDF key lacks required derivation authority.");
        }
        let key_length = key.bytes.len();
        if length_bits == 0 {
            return Ok(Sensitive(Vec::new()));
        }
        let length = length_bits / 8;
        let blocks = length.div_ceil(hash.output_bytes());
        let input_length = hash.output_bytes().checked_add(info.len()).and_then(|n| n.checked_add(1))
            .ok_or_else(|| Fault::new("HKDF input length overflow."))?;
        let peak = temporary.checked_add(length).and_then(|n| n.checked_add(input_length))
            .and_then(|n| n.checked_add(hash.output_bytes() * 2))
            .ok_or_else(|| Fault::new("HKDF peak length overflow."))?;
        if self.value_bytes.checked_add(peak).is_none_or(|total| total > self.limits.heap.retained_values) {
            return Err(Fault::new("Retained value limit reached deriving HKDF bits."));
        }
        self.work(blocks.saturating_mul(key_length.saturating_add(salt.len()).saturating_add(info.len()).saturating_add(hash.block() * 4)))?;
        let key = self.object(id)?.crypto_key.as_ref().ok_or_else(|| Fault::new("HKDF key retired during derivation."))?;
        let prk = Sensitive(hmac(hash, &salt, &key.bytes));
        let mut previous = Sensitive(Vec::new());
        let mut output = Sensitive(Vec::new());
        output.0.try_reserve_exact(length).map_err(|_| Fault::new("Unable to reserve HKDF output."))?;
        for counter in 1..=blocks {
            let mut input = Sensitive(Vec::new());
            input.0.try_reserve_exact(previous.0.len().saturating_add(info.len()).saturating_add(1))
                .map_err(|_| Fault::new("Unable to reserve HKDF block input."))?;
            input.0.extend_from_slice(&previous.0);
            input.0.extend_from_slice(&info);
            input.0.push(counter as u8);
            previous = Sensitive(hmac(hash, &prk.0, &input.0));
            let take = (length - output.0.len()).min(previous.0.len());
            output.0.extend_from_slice(&previous.0[..take]);
        }
        Ok(output)
    }

    fn hkdf_derive_bits(&mut self, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        let output = self.hkdf_derive(args, host, "deriveBits", None)?;
        let buffer = self.new_buffer(output.0.len())?;
        self.buffer_bytes_mut(buffer)?.copy_from_slice(&output.0);
        Ok(Value::Object(buffer))
    }

    fn pbkdf2_derive(&mut self, args: &[Value], host: &mut dyn Host, method: &str, requested_length: Option<usize>) -> Result<Sensitive, Fault> {
        self.hmac_secure(method, args, host)?;
        let name = self.hmac_algorithm_name(&args[0], host)?;
        let Value::Object(algorithm_id) = args[0] else {
            return Err(Fault::exception("SyntaxError", "PBKDF2 derivation requires parameters."));
        };
        let hash_value = self.get_property_with_host(algorithm_id, "hash", host)?;
        let hash_name = self.hmac_algorithm_name(&hash_value, host)?;
        let salt_value = self.get_property_with_host(algorithm_id, "salt", host)?;
        let salt_range = self.binary_source_range(&salt_value)?;
        if self.buffer_is_detached(salt_range.0) {
            return Err(Fault::exception("TypeError", "PBKDF2 salt is detached."));
        }
        if self.value_bytes.checked_add(salt_range.2).is_none_or(|total| total > self.limits.heap.retained_values) {
            return Err(Fault::new("Retained value limit reached deriving PBKDF2 bits."));
        }
        self.work(salt_range.2)?;
        let mut salt = Vec::new();
        salt.try_reserve_exact(salt_range.2).map_err(|_| Fault::new("Unable to reserve PBKDF2 salt."))?;
        salt.extend_from_slice(self.binary_source_bytes(salt_range)?);
        let iterations_value = self.get_property_with_host(algorithm_id, "iterations", host)?;
        if matches!(iterations_value, Value::Null | Value::Undefined) {
            return Err(Fault::exception("TypeError", "PBKDF2 iteration count is required."));
        }
        let primitive = self.primitive_with_hint(iterations_value, false, host)?;
        let number = primitive.script_number()?;
        if !number.is_finite() || number < 0.0 || number > u32::MAX as f64 {
            return Err(Fault::exception("TypeError", "PBKDF2 iteration count is outside unsigned long range."));
        }
        let iterations = number.trunc() as usize;
        let length_bits = if let Some(length) = requested_length { length } else {
            if matches!(args[2], Value::Null | Value::Undefined) {
                return Err(Fault::exception("OperationError", "PBKDF2 output length is required."));
            }
            let length_value = self.copy_value(&args[2])?;
            let primitive = self.primitive_with_hint(length_value, false, host)?;
            let number = primitive.script_number()?;
            if !number.is_finite() || number < 0.0 || number > u32::MAX as f64 {
                return Err(Fault::exception("TypeError", "PBKDF2 output length is outside unsigned long range."));
            }
            number.trunc() as usize
        };
        self.hmac_secure(method, args, host)?;
        if !name.eq_ignore_ascii_case("PBKDF2") {
            return Err(Fault::exception("NotSupportedError", "Only PBKDF2 derivation is supported."));
        }
        let Some(hash) = Hash::from_name(&hash_name) else {
            return Err(Fault::exception("NotSupportedError", "PBKDF2 hash is not supported."));
        };
        if iterations == 0 || length_bits == 0 || length_bits % 8 != 0 {
            return Err(Fault::exception("OperationError", "PBKDF2 requires positive iterations and whole output bytes."));
        }
        let Value::Object(id) = args[1] else { return Err(Fault::exception("TypeError", "A genuine PBKDF2 CryptoKey is required.")); };
        let key = self.object(id)?.crypto_key.as_ref().ok_or_else(|| Fault::exception("TypeError", "A genuine PBKDF2 CryptoKey is required."))?;
        let authority = if method == "deriveKey" { 8 } else { 4 };
        if key.algorithm != KeyAlgorithm::Pbkdf2 || key.usages & authority == 0 {
            return Err(Fault::exception("InvalidAccessError", "PBKDF2 key lacks derivation authority."));
        }
        let key_length = key.bytes.len();
        let length = length_bits / 8;
        let blocks = length.div_ceil(hash.output_bytes());
        if blocks > u32::MAX as usize { return Err(Fault::exception("OperationError", "PBKDF2 output is too long.")); }
        let peak = salt.len().checked_mul(2).and_then(|n| n.checked_add(key_length))
            .and_then(|n| n.checked_add(length)).and_then(|n| n.checked_add(hash.output_bytes() * 3))
            .and_then(|n| n.checked_add(4)).ok_or_else(|| Fault::new("PBKDF2 peak length overflow."))?;
        if self.value_bytes.checked_add(peak).is_none_or(|total| total > self.limits.heap.retained_values) {
            return Err(Fault::new("Retained value limit reached deriving PBKDF2 bits."));
        }
        self.work(blocks.saturating_mul(iterations)
            .saturating_mul(key_length.saturating_add(hash.block() * 4))
            .saturating_add(blocks.saturating_mul(salt.len()))
            .saturating_add(peak))?;
        self.check_execution_time()?;
        let mut password = Sensitive(Vec::new());
        password.0.try_reserve_exact(key_length).map_err(|_| Fault::new("Unable to reserve PBKDF2 password."))?;
        password.0.extend_from_slice(&self.object(id)?.crypto_key.as_ref().ok_or_else(|| Fault::new("PBKDF2 key retired during derivation."))?.bytes);
        let mut output = Sensitive(Vec::new());
        output.0.try_reserve_exact(length).map_err(|_| Fault::new("Unable to reserve PBKDF2 output."))?;
        for counter in 1..=blocks {
            self.check_execution_time()?;
            let mut input = Vec::new();
            input.try_reserve_exact(salt.len().saturating_add(4)).map_err(|_| Fault::new("Unable to reserve PBKDF2 block input."))?;
            input.extend_from_slice(&salt);
            input.extend_from_slice(&(counter as u32).to_be_bytes());
            let mut u = Sensitive(hmac(hash, &password.0, &input));
            let mut block = Sensitive(u.0.clone());
            for round in 1..iterations {
                if round & 1023 == 0 { self.check_execution_time()?; }
                u = Sensitive(hmac(hash, &password.0, &u.0));
                for (target, byte) in block.0.iter_mut().zip(&u.0) { *target ^= *byte; }
            }
            let take = (length - output.0.len()).min(block.0.len());
            output.0.extend_from_slice(&block.0[..take]);
        }
        Ok(output)
    }

    fn pbkdf2_derive_bits(&mut self, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        let output = self.pbkdf2_derive(args, host, "deriveBits", None)?;
        let buffer = self.new_buffer(output.0.len())?;
        self.buffer_bytes_mut(buffer)?.copy_from_slice(&output.0);
        Ok(Value::Object(buffer))
    }

    fn kdf_derive_bits(&mut self, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        self.hmac_secure("deriveBits", args, host)?;
        let name = self.hmac_algorithm_name(&args[0], host)?;
        if name.eq_ignore_ascii_case("PBKDF2") { self.pbkdf2_derive_bits(args, host) }
        else { self.hkdf_derive_bits(args, host) }
    }

    fn kdf_derive_key(&mut self, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        self.hmac_secure("deriveKey", args, host)?;
        let source_name = self.hmac_algorithm_name(&args[0], host)?;
        let pbkdf2 = source_name.eq_ignore_ascii_case("PBKDF2");
        let name = self.hmac_algorithm_name(&args[2], host)?;
        let Value::Object(algorithm_id) = args[2] else {
            return self.hmac_error("SyntaxError", "Derived HMAC key requires a hash algorithm.");
        };
        if name.eq_ignore_ascii_case("AES-GCM") {
            let length_value = self.get_property_with_host(algorithm_id, "length", host)?;
            let primitive = self.primitive_with_hint(length_value, false, host)?;
            let number = primitive.script_number()?;
            if !number.is_finite() || number < 0.0 || number > u32::MAX as f64 {
                return Err(Fault::exception("TypeError", "AES-GCM length is outside unsigned long range."));
            }
            let length_bits = number.trunc() as usize;
            let extractable = args[3].truthy();
            let usages = self.aes_gcm_usages(&args[4], host)?;
            self.hmac_secure("deriveKey", args, host)?;
            if !matches!(length_bits, 128 | 192 | 256) {
                return self.hmac_error("OperationError", "AES-GCM key length must be 128, 192 or 256 bits.");
            }
            let mut output = if pbkdf2 {
                self.pbkdf2_derive(args, host, "deriveKey", Some(length_bits))?
            } else {
                self.hkdf_derive(args, host, "deriveKey", Some(length_bits))?
            };
            let key = Key {
                bytes: std::mem::take(&mut output.0),
                algorithm: KeyAlgorithm::AesGcm, usages, length_bits, extractable,
            };
            return self.hmac_publish_key(key);
        }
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
        self.hmac_secure("deriveKey", args, host)?;
        if !name.eq_ignore_ascii_case("HMAC") {
            return self.hmac_error("NotSupportedError", "Only HMAC key derivation is supported.");
        }
        let Some(hash) = Hash::from_name(&hash_name) else {
            return self.hmac_error("NotSupportedError", "Derived HMAC hash is not supported.");
        };
        let length_bits = requested_length.unwrap_or(hash.block() * 8);
        if length_bits == 0 || length_bits % 8 != 0 {
            return self.hmac_error("OperationError", "Derived HMAC key length must be positive whole bytes.");
        }
        let mut output = if pbkdf2 {
            self.pbkdf2_derive(args, host, "deriveKey", Some(length_bits))?
        } else {
            self.hkdf_derive(args, host, "deriveKey", Some(length_bits))?
        };
        let key = Key {
            bytes: std::mem::take(&mut output.0),
            algorithm: KeyAlgorithm::Hmac(hash), usages, length_bits, extractable,
        };
        self.hmac_publish_key(key)
    }

    fn aes_gcm_crypt(&mut self, method: &str, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        self.hmac_secure(method, args, host)?;
        let name = self.hmac_algorithm_name(&args[0], host)?;
        let Value::Object(algorithm_id) = args[0] else {
            return self.hmac_error("SyntaxError", "AES-GCM parameters are required.");
        };
        let iv_value = self.get_property_with_host(algorithm_id, "iv", host)?;
        let iv_range = self.binary_source_range(&iv_value)?;
        if self.buffer_is_detached(iv_range.0) {
            return Err(Fault::exception("TypeError", "AES-GCM IV is detached."));
        }
        if !(8..=64).contains(&iv_range.2) {
            return self.hmac_error("OperationError", "AES-GCM IV must be between 64 and 512 bits.");
        }
        let mut iv = [0u8; 64];
        iv[..iv_range.2].copy_from_slice(self.binary_source_bytes(iv_range)?);
        let aad_value = self.get_property_with_host(algorithm_id, "additionalData", host)?;
        let aad_range = if matches!(aad_value, Value::Undefined) {
            None
        } else {
            let range = self.binary_source_range(&aad_value)?;
            if self.buffer_is_detached(range.0) {
                return Err(Fault::exception("TypeError", "AES-GCM additional data is detached."));
            }
            Some(range)
        };
        let tag_value = self.get_property_with_host(algorithm_id, "tagLength", host)?;
        let tag_bytes = if matches!(tag_value, Value::Undefined) { 16 } else {
            let primitive = self.primitive_with_hint(tag_value, false, host)?;
            let number = primitive.script_number()?;
            if !number.is_finite() || number < 0.0 || number > u32::MAX as f64 {
                return Err(Fault::exception("TypeError", "AES-GCM tag length is outside unsigned long range."));
            }
            let bits = number.trunc() as usize;
            if !matches!(bits, 96 | 104 | 112 | 120 | 128) {
                return self.hmac_error("OperationError", "AES-GCM tag length must be 96, 104, 112, 120 or 128 bits.");
            }
            bits / 8
        };
        if iv_range.2 != 12 && tag_bytes != 16 {
            return self.hmac_error("OperationError", "Non-96-bit AES-GCM IVs require a 128-bit tag.");
        }
        let data_range = self.binary_source_range(&args[2])?;
        if self.buffer_is_detached(data_range.0) {
            return Err(Fault::exception("TypeError", "AES-GCM data is detached."));
        }
        let aad_length = aad_range.map_or(0, |range| range.2);
        if data_range.2 > 1_048_592 || aad_length > 1_048_576 {
            return self.hmac_error("OperationError", "AES-GCM data exceeds the bounded input limit.");
        }
        self.hmac_secure(method, args, host)?;
        if !name.eq_ignore_ascii_case("AES-GCM") {
            return self.hmac_error("NotSupportedError", "Only AES-GCM encryption is supported.");
        }
        let Value::Object(id) = args[1] else {
            return Err(Fault::exception("TypeError", "A genuine AES-GCM CryptoKey is required."));
        };
        let key = self.object(id)?.crypto_key.as_ref().ok_or_else(|| Fault::exception("TypeError", "A genuine AES-GCM CryptoKey is required."))?;
        let authority = match method { "encrypt" => 16, "decrypt" => 32, "wrapKey" => 64, "unwrapKey" => 128, _ => unreachable!() };
        if key.algorithm != KeyAlgorithm::AesGcm || key.usages & authority == 0 {
            return self.hmac_error("InvalidAccessError", "AES-GCM key lacks the requested usage.");
        }
        let secret = Sensitive(key.bytes.clone());
        let peak = data_range.2.checked_mul(3).and_then(|n| n.checked_add(aad_length))
            .and_then(|n| n.checked_add(secret.0.len())).and_then(|n| n.checked_add(64))
            .ok_or_else(|| Fault::new("AES-GCM peak length overflow."))?;
        if self.value_bytes.checked_add(peak).is_none_or(|total| total > self.limits.heap.retained_values) {
            return Err(Fault::new("Retained value limit reached during AES-GCM."));
        }
        self.work(peak.saturating_mul(2))?;
        self.check_execution_time()?;
        let mut aad = Vec::new();
        aad.try_reserve_exact(aad_length).map_err(|_| Fault::new("Unable to reserve AES-GCM additional data."))?;
        if let Some(range) = aad_range { aad.extend_from_slice(self.binary_source_bytes(range)?); }
        let mut input = Sensitive(Vec::new());
        input.0.try_reserve_exact(data_range.2).map_err(|_| Fault::new("Unable to reserve AES-GCM data."))?;
        input.0.extend_from_slice(self.binary_source_bytes(data_range)?);
        self.check_execution_time()?;
        let output = if matches!(method, "encrypt" | "wrapKey") {
            crate::crypto_aes_gcm::seal_with_iv(&secret.0, &iv[..iv_range.2], &aad, &input.0, tag_bytes)
        } else {
            crate::crypto_aes_gcm::open_with_iv(&secret.0, &iv[..iv_range.2], &aad, &input.0, tag_bytes)
        }.map_err(|_| Fault::exception("OperationError", "AES-GCM operation failed."))?;
        let output = Sensitive(output);
        let buffer = self.new_buffer(output.0.len())?;
        self.buffer_bytes_mut(buffer)?.copy_from_slice(&output.0);
        Ok(Value::Object(buffer))
    }

    fn aes_gcm_wrap_key(&mut self, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        self.hmac_secure("wrapKey", args, host)?;
        let format_value = self.copy_value(&args[0])?;
        let format = self.hmac_text(format_value, host)?;
        if format != "raw" { return self.hmac_error("NotSupportedError", "Only raw AES-GCM key wrapping is supported."); }
        let Value::Object(id) = args[1] else {
            return Err(Fault::exception("TypeError", "A genuine AES-GCM CryptoKey is required."));
        };
        let key = self.object(id)?.crypto_key.as_ref()
            .ok_or_else(|| Fault::exception("TypeError", "A genuine AES-GCM CryptoKey is required."))?;
        if key.algorithm != KeyAlgorithm::AesGcm {
            return self.hmac_error("NotSupportedError", "Only AES-GCM raw keys can be wrapped.");
        }
        if !key.extractable { return self.hmac_error("InvalidAccessError", "Wrapped key is not extractable."); }
        let raw = Sensitive(key.bytes.clone());
        self.hmac_secure("wrapKey", args, host)?;
        let marker = self.inhibit_transient_collection_for("crypto-key-wrap");
        let result = (|| {
            let input = self.new_buffer(raw.0.len())?;
            self.buffer_bytes_mut(input)?.copy_from_slice(&raw.0);
            let crypt_args = [args[3].clone(), args[2].clone(), Value::Object(input)];
            let result = self.aes_gcm_crypt("wrapKey", &crypt_args, host);
            self.buffer_bytes_mut(input)?.fill(0);
            result
        })();
        self.restore_transient_marker(marker);
        result
    }

    fn aes_gcm_unwrap_key(&mut self, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        self.hmac_secure("unwrapKey", args, host)?;
        let format_value = self.copy_value(&args[0])?;
        let format = self.hmac_text(format_value, host)?;
        if format != "raw" { return self.hmac_error("NotSupportedError", "Only raw AES-GCM key unwrapping is supported."); }
        let name = self.hmac_algorithm_name(&args[4], host)?;
        if !name.eq_ignore_ascii_case("AES-GCM") {
            return self.hmac_error("NotSupportedError", "Only AES-GCM raw keys can be unwrapped.");
        }
        let extractable = args[5].truthy();
        let usages = self.aes_gcm_usages(&args[6], host)?;
        self.hmac_secure("unwrapKey", args, host)?;
        let marker = self.inhibit_transient_collection_for("crypto-key-unwrap");
        let result = (|| {
            let crypt_args = [args[3].clone(), args[2].clone(), args[1].clone()];
            let Value::Object(output) = self.aes_gcm_crypt("unwrapKey", &crypt_args, host)? else {
                return Err(Fault::new("AES-GCM unwrapping did not produce key bytes."));
            };
            let decoded = (|| {
                let raw = Sensitive(self.buffer_bytes(output)?.to_vec());
                if !matches!(raw.0.len(), 16 | 24 | 32) {
                    return self.hkdf_error("DataError", "AES-GCM raw key must be 128, 192 or 256 bits.");
                }
                Ok(raw)
            })();
            self.buffer_bytes_mut(output)?.fill(0);
            let mut raw = decoded?;
            let length_bits = raw.0.len() * 8;
            self.hmac_publish_key(Key {
                bytes: std::mem::take(&mut raw.0), algorithm: KeyAlgorithm::AesGcm,
                usages, length_bits, extractable,
            })
        })();
        self.restore_transient_marker(marker);
        result
    }

    pub(super) fn crypto_subtle_hmac(&mut self, method: &str, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        let result = match method {
            "importKey" => self.hmac_import(args, host),
            "generateKey" => self.hmac_generate(args, host),
            "exportKey" => self.hmac_export(args, host),
            "sign" | "verify" => self.hmac_sign_verify(method, args, host),
            "deriveBits" => self.kdf_derive_bits(args, host),
            "deriveKey" => self.kdf_derive_key(args, host),
            "encrypt" | "decrypt" => self.aes_gcm_crypt(method, args, host),
            "wrapKey" => self.aes_gcm_wrap_key(args, host),
            "unwrapKey" => self.aes_gcm_unwrap_key(args, host),
            _ => unreachable!(),
        };
        let marker = self.hold_from_here();
        let kept = match &result {
            Ok(value) => self.push_transient_value(value),
            Err(fault) => match fault.exception.as_deref() {
                Some(super::Exception::Value(value)) => self.push_transient_value(value),
                _ => Ok(()),
            },
        };
        let promise = kept.and_then(|()| self.promise_from_native_result(result));
        self.release_hold(marker);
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
    fn canonical_jwk_base64url_bytes_and_invalid_tails() {
        assert_eq!(jwk_encode(&[1, 2, 3]).unwrap(), "AQID");
        assert_eq!(jwk_decode("AQID").unwrap(), vec![1, 2, 3]);
        assert_eq!(jwk_encode(&[0xfb, 0xff]).unwrap(), "-_8");
        assert_eq!(jwk_decode("-_8").unwrap(), vec![0xfb, 0xff]);
        for invalid in ["A", "AQI=", "AQJ", "-_9", "a+b/"] {
            assert!(jwk_decode(invalid).is_err(), "{invalid}");
        }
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
