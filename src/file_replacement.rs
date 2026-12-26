//! The last step of a save: the finished new file takes the name of the old.
//!
//! Windows refuses that step while any program has the old file open, and it
//! keeps the name of a removed file taken for as long. Virus scanners, search
//! and backup programs open a file for a moment right after it was written,
//! and so does another window that reads it. Such a moment is waited for.

use std::io;
use std::time::{Duration, Instant};

/// How long a save waits. The window that saves stands still for this time.
const PATIENCE: Duration = Duration::from_millis(250);
const PAUSE: Duration = Duration::from_millis(5);

/// Whether another program that has a file open can be the reason.
fn held_elsewhere(error: &io::Error) -> bool {
    // ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION, ERROR_DELETE_PENDING.
    // The first also stands for a missing permission, which stays an error.
    cfg!(windows) && matches!(error.raw_os_error(), Some(5 | 32 | 303))
}

/// Repeats `step` for a moment while another program has the file open. The
/// last refusal is the result if that takes too long.
fn patiently<T, E>(
    mut step: impl FnMut() -> io::Result<T>, refused: impl FnOnce(io::Error) -> E, before_repeat: impl Fn() -> Result<(), E>,
) -> Result<T, E> {
    let begin = Instant::now();
    loop {
        match step() {
            Err(error) if held_elsewhere(&error) && begin.elapsed() < PATIENCE => {
                std::thread::sleep(PAUSE);
                before_repeat()?;
            }
            result => return result.map_err(refused),
        }
    }
}

/// Creates a lock file. The name of the lock before it can still be taken,
/// although its writer has removed it.
pub(super) fn create(step: impl FnMut() -> io::Result<std::fs::File>) -> io::Result<std::fs::File> {
    patiently(step, |error| error, || Ok(()))
}

/// Moves the opened file `new` over `destination`. Its own pathname may name a
/// different file by now, so only the handle counts. `unchanged` runs before
/// each repeated try, because the wait gives others time to change something.
#[cfg(windows)]
pub(crate) fn replace(
    new: &std::fs::File, destination: &std::path::Path, what: &str, unchanged: impl Fn() -> Result<(), String>,
) -> Result<(), String> {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::AsRawHandle;

    #[repr(C)]
    struct FileRenameInfo {
        replace_if_exists: u32,
        root_directory: *mut c_void,
        file_name_length: u32,
        file_name: [u16; 1],
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn SetFileInformationByHandle(
            file: *mut c_void, class: i32, information: *const c_void, length: u32,
        ) -> i32;
    }

    let name: Vec<u16> = destination.as_os_str().encode_wide().chain(Some(0)).collect();
    let offset = std::mem::offset_of!(FileRenameInfo, file_name);
    let sizes = (name.len() - 1).checked_mul(size_of::<u16>()).zip(name.len().checked_mul(size_of::<u16>()).and_then(|bytes| bytes.checked_add(offset)));
    let (Some(name_bytes), Some(buffer_bytes)) = (sizes.and_then(|(name, _)| u32::try_from(name).ok()), sizes.and_then(|(_, all)| u32::try_from(all).ok()))
    else { return Err(format!("The path of {what} is too long.")); };
    let mut buffer = vec![0u64; (buffer_bytes as usize).div_ceil(size_of::<u64>())];
    let info = buffer.as_mut_ptr().cast::<FileRenameInfo>();
    // SAFETY: the buffer is aligned and has room for the header and the name.
    unsafe {
        (*info).replace_if_exists = 1;
        (*info).root_directory = std::ptr::null_mut();
        (*info).file_name_length = name_bytes;
        std::ptr::copy_nonoverlapping(name.as_ptr(),
            std::ptr::addr_of_mut!((*info).file_name).cast::<u16>(), name.len());
    }
    // SAFETY: the handle is open, and the information lives through the call.
    patiently(|| if unsafe { SetFileInformationByHandle(new.as_raw_handle(), 3, info.cast(), buffer_bytes) } == 0 {
        Err(io::Error::last_os_error())
    } else { Ok(()) }, |error| format!("Cannot replace {what}: {error}"), unchanged)
}

#[cfg(test)]
#[path = "file_replacement_tests.rs"]
pub(crate) mod tests;
