//! Windows credential verification and user-scoped DPAPI wrapping.
//!
//! API contracts: Microsoft Learn, CredUIPromptForWindowsCredentialsW,
//! CredUnPackAuthenticationBufferW, LogonUserW, GetTokenInformation,
//! CryptProtectData and CryptUnprotectData. This module contains original FFI
//! glue and no copied implementation. No Windows password is saved or logged.

use std::ffi::c_void;
use std::mem::{size_of, size_of_val};
use std::ptr::{null, null_mut};
use std::sync::atomic::{compiler_fence, Ordering};

type Handle = *mut c_void;
const ERROR_CANCELLED: u32 = 1223;
const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
const TOKEN_QUERY: u32 = 0x0008;
const TOKEN_USER: u32 = 1;
const LOGON32_LOGON_INTERACTIVE: u32 = 2;
const LOGON32_PROVIDER_DEFAULT: u32 = 0;
const CREDUIWIN_SECURE_PROMPT: u32 = 0x1000;
const CRED_PACK_PROTECTED_CREDENTIALS: u32 = 1;
const CRYPTPROTECT_UI_FORBIDDEN: u32 = 1;
const MAX_WRAPPED_KEY_BYTES: usize = 64 * 1024;
const MAX_AUTH_BUFFER_BYTES: usize = 1024 * 1024;
const MAX_CREDENTIAL_UNITS: u32 = 32768;
// Purpose separation, not a secret and not an extra password-derived key.
const KEY_PURPOSE: &[u8] = b"ChezCat/local-password-vault/key/v1";

#[repr(C)]
struct CredUiInfo {
    size: u32,
    owner: Handle,
    message: *const u16,
    caption: *const u16,
    banner: Handle,
}

#[repr(C)]
struct DataBlob {
    len: u32,
    data: *mut u8,
}

#[repr(C)]
struct TokenUser {
    sid: *mut c_void,
    attributes: u32,
}

#[link(name = "credui")]
extern "system" {
    fn CredUIPromptForWindowsCredentialsW(
        info: *const CredUiInfo,
        auth_error: u32,
        auth_package: *mut u32,
        input: *const c_void,
        input_len: u32,
        output: *mut *mut c_void,
        output_len: *mut u32,
        save: *mut i32,
        flags: u32,
    ) -> u32;
    fn CredUnPackAuthenticationBufferW(
        flags: u32,
        auth_buffer: *mut c_void,
        auth_buffer_len: u32,
        username: *mut u16,
        username_len: *mut u32,
        domain: *mut u16,
        domain_len: *mut u32,
        password: *mut u16,
        password_len: *mut u32,
    ) -> i32;
}

#[link(name = "advapi32")]
extern "system" {
    fn LogonUserW(
        username: *const u16,
        domain: *const u16,
        password: *const u16,
        logon_type: u32,
        provider: u32,
        token: *mut Handle,
    ) -> i32;
    fn OpenProcessToken(process: Handle, access: u32, token: *mut Handle) -> i32;
    fn GetTokenInformation(
        token: Handle,
        class: u32,
        info: *mut c_void,
        info_len: u32,
        required_len: *mut u32,
    ) -> i32;
    fn IsValidSid(sid: *mut c_void) -> i32;
    fn EqualSid(first: *mut c_void, second: *mut c_void) -> i32;
    fn CredIsMarshaledCredentialW(credential: *const u16) -> i32;
}

#[link(name = "crypt32")]
extern "system" {
    fn CryptProtectData(
        input: *mut DataBlob,
        description: *const u16,
        entropy: *mut DataBlob,
        reserved: *mut c_void,
        prompt: *mut c_void,
        flags: u32,
        output: *mut DataBlob,
    ) -> i32;
    fn CryptUnprotectData(
        input: *mut DataBlob,
        description: *mut *mut u16,
        entropy: *mut DataBlob,
        reserved: *mut c_void,
        prompt: *mut c_void,
        flags: u32,
        output: *mut DataBlob,
    ) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentProcess() -> Handle;
    fn GetLastError() -> u32;
    fn CloseHandle(handle: Handle) -> i32;
    fn LocalFree(memory: *mut c_void) -> *mut c_void;
}

#[link(name = "ole32")]
extern "system" {
    fn CoTaskMemFree(memory: *mut c_void);
}

fn windows_error(operation: &str, code: u32) -> String {
    format!("{operation} (Windows error {code}).")
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}

// Volatile writes make erasure of these owned buffers observable to the compiler.
// They cannot guarantee erasure of OS-owned memory, registers or prior copies.
unsafe fn wipe(memory: *mut u8, len: usize) {
    for offset in 0..len {
        std::ptr::write_volatile(memory.add(offset), 0);
    }
    compiler_fence(Ordering::SeqCst);
}

struct Token(Handle);

impl Drop for Token {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CloseHandle(self.0) };
        }
    }
}

struct CredentialBlob {
    data: *mut c_void,
    len: u32,
}

impl Drop for CredentialBlob {
    fn drop(&mut self) {
        if !self.data.is_null() {
            unsafe {
                wipe(self.data.cast(), self.len as usize);
                CoTaskMemFree(self.data);
            }
        }
    }
}

struct LocalBlob(DataBlob);

impl LocalBlob {
    fn empty() -> Self {
        Self(DataBlob { len: 0, data: null_mut() })
    }
}

impl Drop for LocalBlob {
    fn drop(&mut self) {
        if !self.0.data.is_null() {
            unsafe {
                wipe(self.0.data, self.0.len as usize);
                LocalFree(self.0.data.cast());
            }
        }
    }
}

struct WideSecret(Vec<u16>);

impl WideSecret {
    fn zeroed(len: u32) -> Result<Self, String> {
        if len > MAX_CREDENTIAL_UNITS {
            return Err("The Windows credential field is too large.".into());
        }
        Ok(Self(vec![0; len.max(1) as usize]))
    }

    fn from_units(units: &[u16]) -> Self {
        let mut value = Vec::with_capacity(units.len() + 1);
        value.extend_from_slice(units);
        value.push(0);
        Self(value)
    }

    fn units(&self) -> Result<&[u16], String> {
        let end = self.0.iter().position(|unit| *unit == 0)
            .ok_or("Windows returned an unterminated credential field.")?;
        Ok(&self.0[..end])
    }
}

impl Drop for WideSecret {
    fn drop(&mut self) {
        unsafe { wipe(self.0.as_mut_ptr().cast(), size_of_val(self.0.as_slice())) };
    }
}

// usize storage supplies native pointer alignment for TOKEN_USER and owns the
// SID bytes as long as they are compared. No raw SID outlives this allocation.
struct UserSid(Vec<usize>);

impl UserSid {
    fn from_token(token: &Token) -> Result<Self, String> {
        let mut needed = 0;
        let result = unsafe {
            GetTokenInformation(token.0, TOKEN_USER, null_mut(), 0, &mut needed)
        };
        let code = unsafe { GetLastError() };
        if result != 0 || code != ERROR_INSUFFICIENT_BUFFER {
            return Err(windows_error("Could not inspect the Windows user", code));
        }
        if needed < size_of::<TokenUser>() as u32 || needed > 16 * 1024 {
            return Err("Windows returned an invalid user token size.".into());
        }
        let mut words = vec![0usize; (needed as usize).div_ceil(size_of::<usize>())];
        let available = size_of_val(words.as_slice()) as u32;
        if unsafe {
            GetTokenInformation(token.0, TOKEN_USER, words.as_mut_ptr().cast(), available, &mut needed)
        } == 0 {
            return Err(windows_error("Could not inspect the Windows user", unsafe { GetLastError() }));
        }
        if needed < size_of::<TokenUser>() as u32 || needed > available {
            return Err("Windows returned invalid user token information.".into());
        }
        let result = Self(words);
        result.sid()?;
        Ok(result)
    }

    fn sid(&self) -> Result<*mut c_void, String> {
        let user = unsafe { &*self.0.as_ptr().cast::<TokenUser>() };
        let begin = self.0.as_ptr() as usize;
        let end = begin + size_of_val(self.0.as_slice());
        let address = user.sid as usize;
        // The SID header has eight bytes, followed by at most 15 u32 values.
        if address < begin + size_of::<TokenUser>() || address > end.saturating_sub(8) {
            return Err("Windows returned an invalid user identity.".into());
        }
        let count = unsafe { *user.sid.cast::<u8>().add(1) } as usize;
        if count > 15 || 8 + count * 4 > end - address || unsafe { IsValidSid(user.sid) } == 0 {
            return Err("Windows returned an invalid user identity.".into());
        }
        Ok(user.sid)
    }
}

fn unpack(blob: &CredentialBlob) -> Result<(WideSecret, WideSecret, WideSecret), String> {
    let (mut user_len, mut domain_len, mut password_len) = (0, 0, 0);
    let result = unsafe {
        CredUnPackAuthenticationBufferW(
            CRED_PACK_PROTECTED_CREDENTIALS, blob.data, blob.len,
            null_mut(), &mut user_len, null_mut(), &mut domain_len,
            null_mut(), &mut password_len,
        )
    };
    let code = unsafe { GetLastError() };
    if result != 0 || code != ERROR_INSUFFICIENT_BUFFER {
        return Err(windows_error("Choose the Windows account password sign-in option", code));
    }
    let mut user = WideSecret::zeroed(user_len)?;
    let mut domain = WideSecret::zeroed(domain_len)?;
    let mut password = WideSecret::zeroed(password_len)?;
    user_len = user.0.len() as u32;
    domain_len = domain.0.len() as u32;
    password_len = password.0.len() as u32;
    if unsafe {
        CredUnPackAuthenticationBufferW(
            CRED_PACK_PROTECTED_CREDENTIALS, blob.data, blob.len,
            user.0.as_mut_ptr(), &mut user_len,
            domain.0.as_mut_ptr(), &mut domain_len,
            password.0.as_mut_ptr(), &mut password_len,
        )
    } == 0 {
        return Err(windows_error("Could not read the Windows password credential", unsafe { GetLastError() }));
    }
    if user_len as usize > user.0.len() || domain_len as usize > domain.0.len()
        || password_len as usize > password.0.len() {
        return Err("Windows returned invalid credential lengths.".into());
    }
    let user_units = user.units()?;
    domain.units()?;
    let password_units = password.units()?;
    if user_units.is_empty() || password_units.is_empty() {
        return Err("A nonempty Windows account password is required.".into());
    }
    if unsafe { CredIsMarshaledCredentialW(user.0.as_ptr()) } != 0
        || unsafe { CredIsMarshaledCredentialW(password.0.as_ptr()) } != 0 {
        return Err("Choose the Windows account password sign-in option.".into());
    }
    Ok((user, domain, password))
}

fn logon_identity(user: &WideSecret, domain: &WideSecret) -> Result<(WideSecret, Option<WideSecret>), String> {
    let user = user.units()?;
    let domain = domain.units()?;
    if let Some(separator) = user.iter().position(|unit| *unit == b'\\' as u16) {
        let (prefix, rest) = user.split_at(separator);
        let account = &rest[1..];
        if prefix.is_empty() || account.is_empty() || account.contains(&(b'\\' as u16)) {
            return Err("Windows returned an invalid account name.".into());
        }
        return Ok((WideSecret::from_units(account), Some(WideSecret::from_units(prefix))));
    }
    let domain = if !domain.is_empty() {
        // Preserve the authority supplied by Windows. An email-shaped account
        // within an explicit authority (for example MicrosoftAccount) is not
        // automatically an unqualified UPN.
        Some(WideSecret::from_units(domain))
    } else if user.contains(&(b'@' as u16)) {
        // LogonUser requires a NULL domain for an unqualified UPN.
        None
    } else {
        Some(WideSecret::from_units(&[b'.' as u16]))
    };
    Ok((WideSecret::from_units(user), domain))
}

pub(super) fn authenticate(owner: isize) -> Result<bool, String> {
    let mut current = Token(null_mut());
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut current.0) } == 0 {
        return Err(windows_error("Could not identify the current Windows user", unsafe { GetLastError() }));
    }
    let current_sid = UserSid::from_token(&current)?;
    let caption = wide("ChezCat Password Manager");
    let message = wide("Enter your current Windows account password to access this saved password. Select Password under Sign-in options if needed.");
    let info = CredUiInfo {
        size: size_of::<CredUiInfo>() as u32,
        owner: owner as Handle,
        message: message.as_ptr(),
        caption: caption.as_ptr(),
        banner: null_mut(),
    };
    let mut blob = CredentialBlob { data: null_mut(), len: 0 };
    let mut package = 0;
    // Secure desktop prevents an ordinary application overlay from replacing
    // this native prompt. Do not combine SECURE_PROMPT with GENERIC or save flags.
    let result = unsafe {
        CredUIPromptForWindowsCredentialsW(
            &info, 0, &mut package, null(), 0, &mut blob.data, &mut blob.len,
            null_mut(), CREDUIWIN_SECURE_PROMPT,
        )
    };
    if result == ERROR_CANCELLED {
        return Ok(false);
    }
    if result != 0 {
        return Err(windows_error("Windows password authentication could not start", result));
    }
    if blob.data.is_null() || blob.len == 0 || blob.len as usize > MAX_AUTH_BUFFER_BYTES {
        return Err("Windows returned an invalid credential buffer.".into());
    }
    let (user, domain, password) = unpack(&blob)?;
    let (account, account_domain) = logon_identity(&user, &domain)?;
    let mut authenticated = Token(null_mut());
    let verified = unsafe {
        LogonUserW(
            account.0.as_ptr(), account_domain.as_ref().map_or(null(), |value| value.0.as_ptr()),
            password.0.as_ptr(), LOGON32_LOGON_INTERACTIVE, LOGON32_PROVIDER_DEFAULT,
            &mut authenticated.0,
        )
    };
    let code = unsafe { GetLastError() };
    // End the plaintext credential lifetime before examining the token. All
    // earlier error returns also go through the wiping RAII destructors.
    drop(password);
    drop(blob);
    drop(account);
    drop(account_domain);
    drop(user);
    drop(domain);
    if verified == 0 {
        return Err(windows_error("The Windows account password was not verified", code));
    }
    let authenticated_sid = UserSid::from_token(&authenticated)?;
    if unsafe { EqualSid(current_sid.sid()?, authenticated_sid.sid()?) } == 0 {
        return Err("Use the password for the Windows account running ChezCat.".into());
    }
    Ok(true)
}

fn purpose_blob() -> DataBlob {
    DataBlob { len: KEY_PURPOSE.len() as u32, data: KEY_PURPOSE.as_ptr().cast_mut() }
}

pub(super) fn protect_key(key: &[u8; 32]) -> Result<Vec<u8>, String> {
    let mut input = DataBlob { len: key.len() as u32, data: key.as_ptr().cast_mut() };
    let mut entropy = purpose_blob();
    let mut output = LocalBlob::empty();
    // No LOCAL_MACHINE flag: the wrapping is scoped to this Windows user.
    // No DPAPI prompt: explicit authentication is a separate per-action check.
    if unsafe {
        CryptProtectData(&mut input, null(), &mut entropy, null_mut(), null_mut(),
            CRYPTPROTECT_UI_FORBIDDEN, &mut output.0)
    } == 0 {
        return Err(windows_error("Windows could not protect the password vault key", unsafe { GetLastError() }));
    }
    if output.0.data.is_null() || output.0.len == 0 || output.0.len as usize > MAX_WRAPPED_KEY_BYTES {
        return Err("Windows returned an invalid protected vault key.".into());
    }
    Ok(unsafe { std::slice::from_raw_parts(output.0.data, output.0.len as usize) }.to_vec())
}

pub(super) fn unprotect_key(wrapped: &[u8]) -> Result<[u8; 32], String> {
    if wrapped.is_empty() || wrapped.len() > MAX_WRAPPED_KEY_BYTES {
        return Err("The protected password vault key has an invalid size.".into());
    }
    let mut input = DataBlob { len: wrapped.len() as u32, data: wrapped.as_ptr().cast_mut() };
    let mut entropy = purpose_blob();
    let mut output = LocalBlob::empty();
    if unsafe {
        CryptUnprotectData(&mut input, null_mut(), &mut entropy, null_mut(), null_mut(),
            CRYPTPROTECT_UI_FORBIDDEN, &mut output.0)
    } == 0 {
        return Err(windows_error("Windows could not unlock this account's password vault key", unsafe { GetLastError() }));
    }
    if output.0.data.is_null() || output.0.len != 32 {
        return Err("Windows returned an invalid password vault key.".into());
    }
    let mut key = [0u8; 32];
    key.copy_from_slice(unsafe { std::slice::from_raw_parts(output.0.data, 32) });
    // LocalBlob wipes the native plaintext allocation on this return.
    Ok(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrapped_key_roundtrip_for_current_windows_user() {
        let key = [0x5au8; 32];
        let protected = protect_key(&key).expect("DPAPI protection");
        assert_ne!(protected, key);
        assert_eq!(unprotect_key(&protected).expect("DPAPI unprotection"), key);
    }

    #[test]
    fn invalid_wrapped_key_sizes_are_rejected() {
        assert!(unprotect_key(&[]).is_err());
        assert!(unprotect_key(&vec![0; MAX_WRAPPED_KEY_BYTES + 1]).is_err());
    }

    #[test]
    fn domain_and_upn_names_keep_their_authentication_scope() {
        let empty = WideSecret::from_units(&[]);
        let domain_name = WideSecret::from_units(&"MACHINE\\user".encode_utf16().collect::<Vec<_>>());
        let (user, domain) = logon_identity(&domain_name, &empty).unwrap();
        assert_eq!(String::from_utf16(user.units().unwrap()).unwrap(), "user");
        assert_eq!(String::from_utf16(domain.unwrap().units().unwrap()).unwrap(), "MACHINE");
        let upn = WideSecret::from_units(&"user@example.invalid".encode_utf16().collect::<Vec<_>>());
        let (_, domain) = logon_identity(&upn, &empty).unwrap();
        assert!(domain.is_none());
        let authority = WideSecret::from_units(&"MicrosoftAccount".encode_utf16().collect::<Vec<_>>());
        let (_, domain) = logon_identity(&upn, &authority).unwrap();
        assert_eq!(String::from_utf16(domain.unwrap().units().unwrap()).unwrap(), "MicrosoftAccount");
    }
}
