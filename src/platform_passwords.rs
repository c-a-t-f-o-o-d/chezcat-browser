//! Explicit, authenticated password-copy actions only. Windows clipboard history
//! and cloud synchronization are excluded before the secret format is published.
//! These Windows flags do not restrict other applications reading the clipboard.
//!
//! <https://learn.microsoft.com/windows/win32/dataxchg/clipboard-formats>
//! <https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-setclipboarddata>

use super::*;
use std::cell::Cell;
use std::sync::atomic::{compiler_fence, Ordering};
use std::time::{Duration, Instant};

#[link(name = "user32")]
extern "system" {
    fn RegisterClipboardFormatW(name: *const u16) -> u32;
}

const GMEM_MOVEABLE_ZEROINIT: u32 = 0x0042;
pub(super) const EXPIRY_TIMER: usize = 0x4f46;
const EXPIRY: Duration = Duration::from_secs(30);
const RETRY_MILLIS: u32 = 1_000;

#[derive(Clone, Copy)]
struct Lease {
    window: usize,
    timer: usize,
    sequence: u32,
    deadline: Instant,
}

impl Lease {
    fn with_timer(self, timer: Handle) -> Self {
        Self { timer: timer as usize, ..self }
    }

    fn matches(self, window: Handle, owner: Handle, sequence: u32) -> bool {
        sequence != 0 && self.timer == window as usize && self.sequence == sequence
            && (owner as usize == self.window
                || (self.timer != self.window && owner.is_null()))
    }
}

thread_local! {
    static COPIED: Cell<Option<Lease>> = const { Cell::new(None) };
    #[cfg(test)]
    static TEST_CLEAR_LEASE: Cell<Option<bool>> = const { Cell::new(None) };
}

// The hidden-window regression injects only a clear outcome; it never opens
// or changes the user's actual clipboard.
#[cfg(test)]
pub(super) fn test_clear_result(result: Option<bool>) {
    TEST_CLEAR_LEASE.with(|slot| slot.set(result));
}

#[cfg(test)]
pub(super) fn test_install_lease(window: Handle) {
    COPIED.with(|slot| slot.set(Some(Lease {
        window: window as usize, timer: window as usize, sequence: 44,
        deadline: Instant::now() - Duration::from_millis(1),
    })));
}

#[cfg(test)]
pub(super) fn test_timer_host() -> Option<usize> {
    COPIED.with(Cell::get).map(|lease| lease.timer)
}

struct ExpiryTimer { window: Handle, armed: bool, previous: Option<Lease> }

impl ExpiryTimer {
    unsafe fn arm(window: Handle) -> Result<Self, String> {
        if GetClipboardSequenceNumber() == 0 {
            return Err("Windows cannot track clipboard changes; the password was not copied.".into());
        }
        if SetTimer(window, EXPIRY_TIMER, EXPIRY.as_millis() as u32, None) == 0 {
            return Err("Windows could not schedule password clipboard expiry; the password was not copied.".into());
        }
        let previous = COPIED.with(Cell::get).filter(|lease| lease.timer == window as usize);
        Ok(Self { window, armed: true, previous })
    }
    fn retain(&mut self) { self.armed = false; }
}

impl Drop for ExpiryTimer {
    fn drop(&mut self) {
        if !self.armed { return; }
        unsafe {
            if let Some(previous) = self.previous {
                // SetTimer replaced this window's older lease. A failed new copy
                // must restore its remaining expiry instead of orphaning it.
                let remaining = previous.deadline
                    .checked_duration_since(Instant::now())
                    .map_or(1, |duration| duration.as_millis().clamp(1, u32::MAX as u128) as u32);
                SetTimer(self.window, EXPIRY_TIMER, remaining, None);
            } else {
                KillTimer(self.window, EXPIRY_TIMER);
            }
        }
    }
}

/// Clear only a clipboard still owned by this copy. Recheck after opening it:
/// another application's write can race a pre-open sequence observation.
unsafe fn clear_lease(lease: Lease, window: Handle) -> bool {
    #[cfg(test)]
    if let Some(result) = TEST_CLEAR_LEASE.with(Cell::get) { return result; }
    let before = GetClipboardSequenceNumber();
    if before == 0 { return false; }
    if !lease.matches(window, GetClipboardOwner(), before) {
        return true;
    }
    if OpenClipboard(window) == 0 { return false; }
    let after = GetClipboardSequenceNumber();
    // Zero means the window station cannot prove identity. Keep the lease
    // and retry rather than treating an access failure as replacement data.
    let cleared = if after == 0 {
        false
    } else if !lease.matches(window, GetClipboardOwner(), after) {
        true
    } else {
        EmptyClipboard() != 0
    };
    CloseClipboard();
    cleared
}

/// The UI thread calls this for the dedicated timer. A busy clipboard is
/// retried; replacement content and stale timers are never cleared.
pub(super) unsafe fn expire(window: Handle) {
    let Some(lease) = COPIED.with(Cell::get) else {
        KillTimer(window, EXPIRY_TIMER);
        return;
    };
    if lease.timer != window as usize {
        KillTimer(window, EXPIRY_TIMER);
        return;
    }
    if let Some(remaining) = lease.deadline.checked_duration_since(Instant::now()) {
        let millis = remaining.as_millis().clamp(1, u32::MAX as u128) as u32;
        SetTimer(window, EXPIRY_TIMER, millis, None);
        return;
    }
    if clear_lease(lease, window) {
        COPIED.with(|slot| slot.set(None));
        KillTimer(window, EXPIRY_TIMER);
    } else {
        SetTimer(window, EXPIRY_TIMER, RETRY_MILLIS, None);
    }
}

/// Closing a timer host attempts immediate removal. When the clipboard is
/// briefly busy, a surviving main window retains the same sequence-checked
/// expiry lease. The final process window has no later timer host.
pub(super) unsafe fn retire_window(window: Handle) {
    let Some(lease) = COPIED.with(Cell::get) else {
        KillTimer(window, EXPIRY_TIMER);
        return;
    };
    if lease.timer != window as usize {
        KillTimer(window, EXPIRY_TIMER);
        return;
    }
    if clear_lease(lease, window) {
        COPIED.with(|slot| slot.set(None));
        KillTimer(window, EXPIRY_TIMER);
        return;
    }
    let remaining = lease.deadline.checked_duration_since(Instant::now())
        .map_or(RETRY_MILLIS, |duration| duration.as_millis().clamp(1, u32::MAX as u128) as u32);
    let transferred = super::session_window::all_routes().into_iter()
        .filter(|route| route.hwnd != 0 && route.hwnd != window as usize
            && !route.closing && matches!(route.owner, super::session_window::Owner::Main(_)))
        .find_map(|route| {
            if !super::session_window::native_matches(route) { return None; }
            let timer = route.hwnd as Handle;
            (SetTimer(timer, EXPIRY_TIMER, remaining, None) != 0).then_some(timer)
        });
    COPIED.with(|slot| slot.set(transferred.map(|timer| lease.with_timer(timer))));
    KillTimer(window, EXPIRY_TIMER);
}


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
/// Windows owns the copied secret after success. A checked timer attempts to
/// remove unchanged clipboard content; it cannot restrict other local readers.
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
    // Refuse before publishing if Windows cannot schedule bounded expiry.
    // The guard kills the provisional timer on every failure.
    let mut expiry = ExpiryTimer::arm(window)?;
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
    if let Err(error) = password.publish(CF_UNICODETEXT, "Windows could not place the password on the clipboard.") {
        // An unlock failure can occur after SetClipboardData accepted the secret.
        // While this transaction is still ours, remove any partially published item.
        EmptyClipboard();
        return Err(error);
    }
    let close_result = clipboard.close();
    let sequence = GetClipboardSequenceNumber();
    let owner = GetClipboardOwner();
    if sequence == 0 || owner != window {
        // The item may have been accepted but cannot be tracked. Never erase
        // unrelated replacement content; report the uncertainty to the user.
        return Err("The password was copied, but Windows could not track its clipboard expiry. Replace the clipboard contents now.".into());
    }
    COPIED.with(|slot| slot.set(Some(Lease {
        window: window as usize, timer: window as usize, sequence, deadline: Instant::now() + EXPIRY,
    })));
    expiry.retain();
    close_result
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
    fn expiry_identity_preserves_replacement_clipboard_items() {
        let now = Instant::now();
        let lease = Lease { window: 7, timer: 7, sequence: 44, deadline: now + EXPIRY };
        let owner = 7usize as Handle;
        assert!(lease.matches(owner, owner, 44));
        assert!(!lease.matches(owner, owner, 45));
        assert!(!lease.matches(owner, 9usize as Handle, 44));
        assert!(!lease.matches(owner, owner, 0));
        assert!(lease.deadline.checked_duration_since(now).is_some());
        assert!(lease.deadline.checked_duration_since(now + EXPIRY + Duration::from_millis(1)).is_none());
    }

    #[test]
    fn retired_owner_keeps_only_unchanged_unowned_clipboard_identity() {
        let owner = 7usize as Handle;
        let timer = 9usize as Handle;
        let lease = Lease { window: owner as usize, timer: owner as usize, sequence: 44, deadline: Instant::now() + EXPIRY };
        let retired = lease.with_timer(timer);
        assert!(retired.matches(timer, null_mut(), 44));
        assert!(retired.matches(timer, owner, 44));
        assert!(!retired.matches(timer, null_mut(), 45));
        assert!(!retired.matches(timer, 10usize as Handle, 44));
        assert!(!retired.matches(owner, null_mut(), 44));
    }

    #[test]
    fn invalid_or_oversized_secret_text_is_rejected_before_native_access() {
        assert!(PasswordUnits::new("").is_err());
        assert!(PasswordUnits::new("before\0after").is_err());
        assert!(PasswordUnits::new(&"x".repeat(MAX_CLIPBOARD_BYTES / 2)).is_err());
    }
}
