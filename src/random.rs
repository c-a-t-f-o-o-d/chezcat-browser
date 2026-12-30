//! Fresh operating-system entropy. No clock/PID/hash fallback is permitted.
//! The OS supplies random bytes; our code implements the TLS cryptography.

#[path = "crypto_p256_ecdsa.rs"]
pub(crate) mod p256_ecdsa;
#[path = "crypto_p384_ecdsa.rs"]
pub(crate) mod p384_ecdsa;
#[path = "crypto_p521_ecdsa.rs"]
pub(crate) mod p521_ecdsa;

#[path = "crypto_sha1.rs"]
pub mod sha1;

#[path = "crypto_hmac_sha1.rs"]
pub mod hmac_sha1;

#[path = "crypto_pbkdf2_sha1.rs"]
pub mod pbkdf2_sha1;

#[path = "crypto_pbkdf2_sha256.rs"]
pub mod pbkdf2_sha256;

#[path = "crypto_hkdf_sha1.rs"]
pub mod hkdf_sha1;

#[path = "crypto_hmac_sha384.rs"]
pub mod hmac_sha384;

#[path = "crypto_pbkdf2_sha384.rs"]
pub mod pbkdf2_sha384;

#[path = "crypto_hkdf_sha384.rs"]
pub mod hkdf_sha384;

#[path = "crypto_hmac_sha512.rs"]
pub mod hmac_sha512;

#[path = "crypto_pbkdf2_sha512.rs"]
pub mod pbkdf2_sha512;

#[path = "crypto_hkdf_sha512.rs"]
pub mod hkdf_sha512;

#[cfg(test)]
#[path = "crypto_hmac_sha256_vectors.rs"]
mod hmac_sha256_vectors;

#[cfg(test)]
#[path = "crypto_hmac_sha384_vectors.rs"]
mod hmac_sha384_vectors;

#[cfg(test)]
#[path = "crypto_hkdf_sha256_vectors.rs"]
mod hkdf_sha256_vectors;

#[cfg(test)]
#[path = "crypto_sha256_vectors.rs"]
mod sha256_vectors;

#[cfg(test)]
#[path = "crypto_sha384_vectors.rs"]
mod sha384_vectors;

#[cfg(test)]
#[path = "crypto_sha512_vectors.rs"]
mod sha512_vectors;

#[cfg(target_os = "windows")]
fn windows_length(length: usize) -> Result<u32, String> {
    u32::try_from(length).map_err(|_| "Random-byte request is too large.".into())
}

#[cfg(target_os = "windows")]
fn fill_windows_with(
    bytes: &mut [u8],
    provider: impl FnOnce(*mut std::ffi::c_void, &mut [u8], u32, u32) -> i32,
) -> Result<(), String> {
    let length = windows_length(bytes.len())?;
    if bytes.is_empty() {
        return Ok(());
    }
    let status = provider(std::ptr::null_mut(), bytes, length, 2);
    if status < 0 {
        bytes.fill(0);
        return Err(format!(
            "The Windows random source failed (NTSTATUS {status:#010x})."
        ));
    }
    Ok(())
}

#[cfg(target_os = "windows")]
pub fn fill(bytes: &mut [u8]) -> Result<(), String> {
    use std::ffi::c_void;
    #[link(name = "bcrypt")]
    extern "system" {
        fn BCryptGenRandom(algorithm: *mut c_void, buffer: *mut u8, length: u32, flags: u32)
            -> i32;
    }
    // BCRYPT_USE_SYSTEM_PREFERRED_RNG with a null algorithm handle.
    // The supplied slice owns length writable bytes for the entire native call.
    fill_windows_with(bytes, |algorithm, buffer, length, flags| unsafe {
        BCryptGenRandom(algorithm, buffer.as_mut_ptr(), length, flags)
    })
}

#[cfg(unix)]
pub fn fill(bytes: &mut [u8]) -> Result<(), String> {
    use std::io::Read;
    if bytes.is_empty() {
        return Ok(());
    }
    let result = std::fs::File::open("/dev/urandom").and_then(|mut file| file.read_exact(bytes));
    if let Err(error) = result {
        bytes.fill(0);
        return Err(format!(
            "The operating-system random source failed: {error}"
        ));
    }
    Ok(())
}

#[cfg(not(any(target_os = "windows", unix)))]
pub fn fill(_: &mut [u8]) -> Result<(), String> {
    Err("No secure random source is implemented for this platform.".into())
}

#[cfg(all(test, target_os = "windows"))]
#[path = "crypto_rng_tests.rs"]
mod rng_tests;

#[cfg(test)]
mod tests {
    #[test]
    fn operating_system_supplies_bytes_and_accepts_empty_requests() {
        super::fill(&mut []).unwrap();
        let mut first = [0u8; 64];
        let mut second = [0u8; 64];
        super::fill(&mut first).unwrap();
        super::fill(&mut second).unwrap();
        assert_ne!(first, [0; 64]);
        assert_ne!(first, second);
    }
}
