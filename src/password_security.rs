//! Narrow operating-system boundary for the local password vault.
//!
//! The Windows account password is used only by the native authentication flow,
//! never by the vault's file format. Key wrapping is separate from permission to
//! reveal a saved password: the caller must authenticate for each reveal/copy.
//! DPAPI protects the key for the Windows user; it is not a security boundary
//! against malicious software already running as that user.

#[cfg(target_os = "windows")]
#[path = "password_security_windows.rs"]
mod windows;

pub fn available() -> bool {
    cfg!(target_os = "windows")
}

/// Opens a native Windows password prompt and verifies the current process user.
/// Cancellation returns `Ok(false)`; failed/unsupported authentication is an error.
/// The result is for one caller-controlled action, not a persistent unlock state.
pub fn authenticate(owner: isize) -> Result<bool, String> {
    #[cfg(target_os = "windows")]
    {
        windows::authenticate(owner)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = owner;
        Err("System password authentication is not available on this platform.".into())
    }
}

/// Wraps exactly one AES-256 vault key with the current Windows user's DPAPI key.
pub fn protect_key(key: &[u8; 32]) -> Result<Vec<u8>, String> {
    #[cfg(target_os = "windows")]
    {
        windows::protect_key(key)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = key;
        Err("Protected local password storage is not available on this platform.".into())
    }
}

/// Unwraps a vault key. The caller must clear the returned key after its operation.
pub fn unprotect_key(wrapped: &[u8]) -> Result<[u8; 32], String> {
    #[cfg(target_os = "windows")]
    {
        windows::unprotect_key(wrapped)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = wrapped;
        Err("Protected local password storage is not available on this platform.".into())
    }
}

#[cfg(all(test, not(target_os = "windows")))]
mod tests {
    use super::*;

    #[test]
    fn unsupported_platform_never_authenticates_or_stores_plaintext() {
        assert!(!available());
        assert!(authenticate(0).is_err());
        assert!(protect_key(&[7; 32]).is_err());
        assert!(unprotect_key(&[7; 32]).is_err());
    }
}
