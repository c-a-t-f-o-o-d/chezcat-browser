//! Lock and staged files that a save left behind when its process ended
//! abnormally.
//!
//! A save keeps its lock and its staged file open for as long as it owns
//! them. A file of that kind that no process has open therefore has no running
//! owner. Only such a file is removed, and only through the handle that showed
//! it: a file that took over the same name in the meantime is never touched.
//! Files that a running browser holds, links, folders and files with foreign
//! content stay where they are.

use std::fs::File;
use std::io;
use std::path::Path;

/// A lock holds nothing or the decimal process id of its writer and a line end.
const MAX_LOCK_BYTES: u64 = 12;
/// Directory entries examined by one cleanup. A profile folder holds far fewer.
const MAX_SCANNED_ENTRIES: usize = 65_536;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outcome {
    /// No file has this name.
    Absent,
    /// The file had no running owner and was removed.
    Removed,
    /// A process has the file open, or the file is not ours to remove.
    Kept,
}

/// Creates a writer lock with `create`. When the name is taken by a lock that
/// no running process holds, removes that lock and tries once more.
pub(crate) fn create_lock(
    path: &Path,
    create: impl Fn(&Path) -> io::Result<File>,
) -> io::Result<File> {
    super::file_replacement::create(|| match create(path) {
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists && reclaim_lock(path) => {
            create(path)
        }
        result => result,
    })
}

/// Removes the lock at `path` when no running process holds it. Returns
/// whether the name is free afterwards.
pub(crate) fn reclaim_lock(path: &Path) -> bool {
    remove_unheld(path, is_lock_content) != Outcome::Kept
}

/// Removes the staged files `<name>.tmp-<process>-<number>` beside `target`
/// that no running process holds. Returns how many were removed.
pub(crate) fn remove_sibling_stages(target: &Path) -> usize {
    let (Some(directory), Some(name)) = (target.parent(), target.file_name().and_then(|name| name.to_str()))
    else {
        return 0;
    };
    remove_stages(directory, &format!("{name}.tmp-"), "")
}

/// Removes the files `<prefix><process>-<number><suffix>` in `directory` that
/// no running process holds. Returns how many were removed.
pub(crate) fn remove_stages(directory: &Path, prefix: &str, suffix: &str) -> usize {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return 0;
    };
    let mut removed = 0;
    for entry in entries.take(MAX_SCANNED_ENTRIES).flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if is_stage_name(name, prefix, suffix)
            && remove_unheld(&entry.path(), |_| true) == Outcome::Removed
        {
            removed += 1;
        }
    }
    removed
}

fn is_stage_name(name: &str, prefix: &str, suffix: &str) -> bool {
    let Some(middle) = name.strip_prefix(prefix).and_then(|rest| rest.strip_suffix(suffix)) else {
        return false;
    };
    let Some((process, number)) = middle.split_once('-') else {
        return false;
    };
    (1..=10).contains(&process.len())
        && process.bytes().all(|byte| byte.is_ascii_digit())
        && (1..=20).contains(&number.len())
        && number.bytes().all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
}

fn is_lock_content(file: &File) -> bool {
    use std::io::Read;
    let mut content = Vec::new();
    if file.take(MAX_LOCK_BYTES + 1).read_to_end(&mut content).is_err()
        || content.len() as u64 > MAX_LOCK_BYTES
    {
        return false;
    }
    let digits = content
        .strip_suffix(b"\r\n")
        .or_else(|| content.strip_suffix(b"\n"))
        .unwrap_or(&content);
    digits.len() <= 10 && digits.iter().all(u8::is_ascii_digit)
}

/// Opens `path` so that the open succeeds only while no other handle to the
/// file exists, checks it with `accept`, and removes that same file.
#[cfg(windows)]
fn remove_unheld(path: &Path, accept: impl FnOnce(&File) -> bool) -> Outcome {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    const REPARSE_POINT: u32 = 0x400;
    let opened = std::fs::OpenOptions::new()
        .read(true)
        .access_mode(0x8001_0000) // GENERIC_READ | DELETE
        .share_mode(0) // refused while a writer still has the file open
        .custom_flags(0x0020_0000) // FILE_FLAG_OPEN_REPARSE_POINT: the name itself, never a link target
        .open(path);
    let file = match opened {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Outcome::Absent,
        // A sharing violation means a running writer. Any other refusal is
        // no proof that the owner has ended.
        Err(_) => return Outcome::Kept,
    };
    let ordinary = file
        .metadata()
        .is_ok_and(|metadata| metadata.is_file() && metadata.file_attributes() & REPARSE_POINT == 0);
    if !ordinary || !accept(&file) {
        return Outcome::Kept;
    }
    if remove_open_file(&file).is_ok() {
        Outcome::Removed
    } else {
        Outcome::Kept
    }
}

/// Other hosts give no proof that an owner has ended, so nothing is removed.
#[cfg(not(windows))]
fn remove_unheld(path: &Path, _accept: impl FnOnce(&File) -> bool) -> Outcome {
    match std::fs::symlink_metadata(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Outcome::Absent,
        _ => Outcome::Kept,
    }
}

/// Marks the open file for removal. Windows removes it when this last handle
/// closes, whatever name it has by then.
#[cfg(windows)]
fn remove_open_file(file: &File) -> io::Result<()> {
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle;
    #[link(name = "kernel32")]
    extern "system" {
        fn SetFileInformationByHandle(
            file: *mut c_void,
            class: i32,
            information: *const c_void,
            length: u32,
        ) -> i32;
    }
    let delete_file: i32 = 1; // FILE_DISPOSITION_INFO.DeleteFile
    let done = unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            4, // FileDispositionInfo
            (&delete_file as *const i32).cast(),
            std::mem::size_of_val(&delete_file) as u32,
        )
    };
    if done == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(test)]
#[path = "abandoned_save_files_tests.rs"]
pub(crate) mod tests;
