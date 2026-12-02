//! Explicit, authenticated password-copy actions only. Windows clipboard history
//! and cloud synchronization are excluded before the secret format is published.
//! These Windows flags do not restrict other applications reading the clipboard.
//!
//! <https://learn.microsoft.com/windows/win32/dataxchg/clipboard-formats>
//! <https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-setclipboarddata>

use super::*;
use std::sync::atomic::{compiler_fence, Ordering};

#[link(name = "user32")]
extern "system" {
    fn RegisterClipboardFormatW(name: *const u16) -> u32;
}

const GMEM_MOVEABLE_ZEROINIT: u32 = 0x0042;

unsafe fn wipe(pointer: *mut u8, bytes: usize) {
    for offset in 0..bytes {
        std::ptr::write_volatile(pointer.add(offset), 0);
    }
    compiler_fence(Ordering::SeqCst);
}

struct PasswordUnits(Vec<u16>);

impl PasswordUnits {
    fn new(text: &str) -> Result<Self, String> {
        if text.is_empty() || text.contains('\0') {
            return Err("The password cannot be copied as clipboard text.".into());
        }
        let count = text.encode_utf16().count().checked_add(1)
            .ok_or("The password is too large to copy.")?;
        let bytes = count.checked_mul(size_of::<u16>())
            .ok_or("The password is too large to copy.")?;
        if bytes > MAX_CLIPBOARD_BYTES {
            return Err("The password exceeds this build's clipboard limit.".into());
        }
        let mut units = Self(Vec::new());
        units.0.try_reserve_exact(count)
            .map_err(|_| "Windows could not prepare the password for copying.")?;
        // Unlike ordinary selected text, a password must not have its newline
        // sequences or any other characters normalized during copying.
        units.0.extend(text.encode_utf16());
        units.0.push(0);
        Ok(units)
    }
}

impl Drop for PasswordUnits {
    fn drop(&mut self) {
        unsafe { wipe(self.0.as_mut_ptr().cast(), self.0.len() * size_of::<u16>()) };
    }
}

// Keep each allocation locked while it is ours. A failed publication therefore
// has a valid pointer for wiping; cleanup never has to relock secret memory.
struct StagedData {
    handle: Handle,
    pointer: *mut u8,
    bytes: usize,
}

impl StagedData {
    unsafe fn zeroed(bytes: usize) -> Result<Self, String> {
        let handle = GlobalAlloc(GMEM_MOVEABLE_ZEROINIT, bytes);
        if handle.is_null() {
            return Err("Windows could not allocate protected clipboard data.".into());
        }
        let mut staged = Self { handle, pointer: null_mut(), bytes };
        staged.pointer = GlobalLock(handle).cast();
        if staged.pointer.is_null() {
            // No data was copied into this zero-initialized allocation.
            return Err("Windows could not access protected clipboard data.".into());
        }
        Ok(staged)
    }

    unsafe fn publish(mut self, format: u32, failure: &'static str) -> Result<(), String> {
        if SetClipboardData(format, self.handle).is_null() {
            return Err(failure.into());
        }
        // Windows owns the allocation now. Do not write or free it, including
        // on a later failure. SetClipboardData permits a lock until CloseClipboard.
        let handle = self.handle;
        self.handle = null_mut();
        self.pointer = null_mut();
        SetLastError(0);
        if GlobalUnlock(handle) == 0 && GetLastError() != 0 {
            return Err("Windows accepted the clipboard item but could not release its memory lock.".into());
        }
        Ok(())
    }
}

impl Drop for StagedData {
    fn drop(&mut self) {
        if self.handle.is_null() { return; }
        unsafe {
            if !self.pointer.is_null() {
                wipe(self.pointer, self.bytes);
                GlobalUnlock(self.handle);
            }
            GlobalFree(self.handle);
        }
    }
}

struct ClipboardTransaction(bool);

impl ClipboardTransaction {
    unsafe fn open(window: Handle) -> Result<Self, String> {
        if OpenClipboard(window) == 0 {
            return Err("The clipboard is busy. Try copying the password again.".into());
        }
        Ok(Self(true))
    }

    unsafe fn close(mut self) -> Result<(), String> {
        if CloseClipboard() == 0 {
            return Err("The password was copied, but Windows could not close the clipboard.".into());
        }
        self.0 = false;
        Ok(())
    }
}

impl Drop for ClipboardTransaction {
    fn drop(&mut self) {
        if self.0 { unsafe { CloseClipboard() }; }
    }
}

/// The caller must verify the current Windows account password for this action.
/// Windows owns the copied secret after success; no timer clears later clipboard
/// contents, and these flags are not a boundary against other local applications.
pub(super) unsafe fn copy_password(window: Handle, text: &str) -> Result<(), String> {
    if window.is_null() {
        return Err("A browser window is required to copy a saved password.".into());
    }
    let units = PasswordUnits::new(text)?;
    let names = [
        "ExcludeClipboardContentFromMonitorProcessing",
        "CanIncludeInClipboardHistory",
        "CanUploadToCloudClipboard",
    ];
    let mut formats = [0u32; 3];
    for (format, name) in formats.iter_mut().zip(names) {
        *format = RegisterClipboardFormatW(wide(name).as_ptr());
        if *format == 0 {
            return Err("Windows could not exclude this password from clipboard history and cloud synchronization.".into());
        }
    }
    // Stage all native allocations before replacing the current clipboard.
    // Each flag uses a serialized DWORD zero; the exclusion format accepts any data.
    let excluded = StagedData::zeroed(size_of::<u32>())?;
    let history = StagedData::zeroed(size_of::<u32>())?;
    let cloud = StagedData::zeroed(size_of::<u32>())?;
    let password = StagedData::zeroed(units.0.len() * size_of::<u16>())?;
    std::ptr::copy_nonoverlapping(units.0.as_ptr(), password.pointer.cast(), units.0.len());
    drop(units);

    let clipboard = ClipboardTransaction::open(window)?;
    if EmptyClipboard() == 0 {
        return Err("Windows could not prepare the clipboard for copying.".into());
    }
    // Do not expose CF_UNICODETEXT until every exclusion has been accepted in
    // this same transaction. A partial metadata failure never places a password.
    const METADATA_ERROR: &str = "Windows could not set clipboard privacy flags; the password was not copied.";
    excluded.publish(formats[0], METADATA_ERROR)?;
    history.publish(formats[1], METADATA_ERROR)?;
    cloud.publish(formats[2], METADATA_ERROR)?;
    password.publish(CF_UNICODETEXT, "Windows could not place the password on the clipboard.")?;
    clipboard.close()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_text_preserves_unicode_and_line_endings() {
        let secret = "A\r\nB\nC\r密碼🔑";
        let units = PasswordUnits::new(secret).unwrap();
        assert_eq!(units.0.last(), Some(&0));
        assert_eq!(String::from_utf16(&units.0[..units.0.len() - 1]).unwrap(), secret);
    }

    #[test]
    fn invalid_or_oversized_secret_text_is_rejected_before_native_access() {
        assert!(PasswordUnits::new("").is_err());
        assert!(PasswordUnits::new("before\0after").is_err());
        assert!(PasswordUnits::new(&"x".repeat(MAX_CLIPBOARD_BYTES / 2)).is_err());
    }
}
