//! Browser-owned, bounded downloads. Explicit user actions are the only callers.
//!
//! HTTP uses the same original transport and certificate checks as navigation.
//! That transport buffers at most 32 MiB, so network progress is deliberately
//! indeterminate until it returns. Saving uses a private `.part` file followed by
//! a no-replace publication: an existing file is never overwritten.
//! Download history is session-only; clearing it never removes saved files.

use crate::{http, navigation::Location, random, trust};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

pub const MAX_DOWNLOAD_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_ENTRIES: usize = 50;
pub const MAX_ACTIVE: usize = 3;
const MAX_NAME_BYTES: usize = 160;
const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_COLLISIONS: usize = 1000;
const INTERNET_ZONE_MARKER: &[u8] = b"[ZoneTransfer]\r\nZoneId=3\r\n";
#[cfg(windows)]
const MAX_ZONE_METADATA_BYTES: usize = 64 * 1024;
pub type Wake = Arc<dyn Fn() + Send + Sync>;

#[path = "downloads_shared.rs"]
mod shared;
pub use shared::{Shared, View};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Receiving,
    Saving,
    Cancelling,
    Complete,
    Cancelled,
    Failed(String),
}

impl Status {
    pub fn active(&self) -> bool {
        matches!(self, Self::Receiving | Self::Saving | Self::Cancelling)
    }
}

#[derive(Clone)]
struct Retry {
    location: Location,
    suggested: Option<String>,
}

#[derive(Clone)]
pub struct Entry {
    pub id: u64,
    pub name: String,
    pub source: String,
    pub folder: PathBuf,
    pub status: Status,
    /// Bytes actually written to the staging file, not a guessed transfer size.
    pub bytes: u64,
    pub total: Option<u64>,
    pub path: Option<PathBuf>,
    started: Instant,
    elapsed: Option<Duration>,
    retry: Option<Retry>,
}

impl Entry {
    pub fn elapsed(&self) -> Duration {
        self.elapsed.unwrap_or_else(|| self.started.elapsed())
    }

    pub fn can_retry(&self) -> bool {
        self.retry.is_some() && matches!(self.status, Status::Cancelled | Status::Failed(_))
    }
}

enum Task {
    Request(Location, Option<String>),
    Received(http::Response),
}

enum Update {
    Ready {
        name: String,
        source: String,
        total: u64,
    },
    Written(u64),
    Done(Result<Saved, String>),
}

struct Saved {
    path: PathBuf,
    bytes: u64,
}

struct Worker {
    id: u64,
    cancel: Arc<AtomicBool>,
    receive: mpsc::Receiver<Update>,
    thread: Option<JoinHandle<()>>,
}

#[derive(Default)]
pub struct Manager {
    entries: Vec<Entry>,
    workers: Vec<Worker>,
    next_id: u64,
}

impl Manager {
    /// Most recent first. The list holds at most MAX_ENTRIES entries.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn active_count(&self) -> usize {
        self.workers.len()
    }

    pub fn start(
        &mut self,
        location: Location,
        suggested: Option<String>,
        folder: &Path,
        trust: Arc<trust::Store>,
        wake: Wake,
    ) -> Result<u64, String> {
        validate_source(&location)?;
        let name = proposed_filename(&location, suggested.as_deref(), None, None);
        let source = location.display();
        let retry = Some(Retry {
            location: location.clone(),
            suggested: suggested.clone(),
        });
        self.launch(
            Task::Request(location, suggested),
            name,
            source,
            retry,
            || select_folder(folder),
            trust,
            wake,
        )
    }

    /// Saves the response already fetched by a user navigation. In particular,
    /// this does not repeat a POST request to obtain its attachment a second time.
    pub fn start_received(
        &mut self,
        response: http::Response,
        folder: &Path,
        trust: Arc<trust::Store>,
        wake: Wake,
    ) -> Result<u64, String> {
        validate_response(&response)?;
        let location = web_location(response.url.clone());
        let name = proposed_filename(
            &location,
            None,
            unambiguous_disposition(&response.headers),
            http::response_content_type(&response.headers),
        );
        let retry = (!response.request_is_post).then_some(Retry {
            location,
            suggested: None,
        });
        let source = response.url.display();
        self.launch(
            Task::Received(response),
            name,
            source,
            retry,
            || select_folder(folder),
            trust,
            wake,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn launch(
        &mut self,
        task: Task,
        name: String,
        source: String,
        retry: Option<Retry>,
        select: impl FnOnce() -> Result<(PathBuf, Option<File>), String>,
        trust: Arc<trust::Store>,
        wake: Wake,
    ) -> Result<u64, String> {
        self.poll();
        if self.workers.len() >= MAX_ACTIVE {
            return Err(format!("At most {MAX_ACTIVE} downloads can run at once. Cancel one or wait for it to finish."));
        }
        let (folder, folder_guard) = select()?;
        let id = self
            .next_id
            .checked_add(1)
            .ok_or("The download identifier limit was reached.")?;
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let destination = folder.clone();
        let (send, receive) = mpsc::sync_channel(4);
        let thread = thread::Builder::new()
            .name(format!("chezcat-download-{id}"))
            .spawn(move || {
                let result = perform(
                    task,
                    &destination,
                    folder_guard.as_ref(),
                    &stop,
                    &trust,
                    &send,
                    &wake,
                );
                // A full progress mailbox cannot block cancellation or shutdown.
                // Dropping Manager disconnects the receiver before joining workers.
                let _ = send.send(Update::Done(result));
                wake();
            })
            .map_err(|error| format!("Cannot start a download worker: {error}"))?;
        self.next_id = id;
        while self.entries.len() >= MAX_ENTRIES {
            if let Some(index) = self
                .entries
                .iter()
                .rposition(|entry| !entry.status.active())
            {
                self.entries.remove(index);
            } else {
                // MAX_ACTIVE is lower than MAX_ENTRIES; this is unreachable.
                break;
            }
        }
        self.entries.insert(
            0,
            Entry {
                id,
                name,
                source,
                folder,
                status: Status::Receiving,
                bytes: 0,
                total: None,
                path: None,
                started: Instant::now(),
                elapsed: None,
                retry,
            },
        );
        self.workers.push(Worker {
            id,
            cancel,
            receive,
            thread: Some(thread),
        });
        Ok(id)
    }

    pub fn cancel(&mut self, id: u64) -> bool {
        let Some(worker) = self.workers.iter().find(|worker| worker.id == id) else {
            return false;
        };
        worker.cancel.store(true, Ordering::Relaxed);
        if let Some(entry) = self.entries.iter_mut().find(|entry| entry.id == id) {
            entry.status = Status::Cancelling;
        }
        true
    }

    /// Retrying is another explicit user action. Already-received POST responses
    /// deliberately have no retry action; the originating form owns resubmission.
    pub fn retry(
        &mut self,
        id: u64,
        folder: &Path,
        trust: Arc<trust::Store>,
        wake: Wake,
    ) -> Result<u64, String> {
        let retry = self
            .entries
            .iter()
            .find(|entry| entry.id == id && entry.can_retry())
            .and_then(|entry| entry.retry.clone())
            .ok_or("This download cannot be retried.")?;
        self.start(retry.location, retry.suggested, folder, trust, wake)
    }

    pub fn clear_finished(&mut self) -> usize {
        let before = self.entries.len();
        self.entries.retain(|entry| entry.status.active());
        before - self.entries.len()
    }

    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        let mut completed = Vec::new();
        for worker in &self.workers {
            loop {
                let message = match worker.receive.try_recv() {
                    Ok(message) => message,
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        if let Some(entry) =
                            self.entries.iter_mut().find(|entry| entry.id == worker.id)
                        {
                            if entry.status.active() {
                                entry.status = Status::Failed(
                                    "The download worker ended unexpectedly.".into(),
                                );
                                entry.elapsed = Some(entry.started.elapsed());
                                changed = true;
                            }
                        }
                        completed.push(worker.id);
                        break;
                    }
                };
                let Some(entry) = self.entries.iter_mut().find(|entry| entry.id == worker.id)
                else {
                    break;
                };
                changed = true;
                match message {
                    Update::Ready {
                        name,
                        source,
                        total,
                    } => {
                        entry.name = name;
                        entry.source = source;
                        entry.total = Some(total);
                        if !matches!(entry.status, Status::Cancelling) {
                            entry.status = Status::Saving;
                        }
                    }
                    Update::Written(bytes) => entry.bytes = bytes,
                    Update::Done(result) => {
                        entry.elapsed = Some(entry.started.elapsed());
                        match result {
                            Ok(saved) => {
                                // A cancel arriving after atomic publication cannot
                                // honestly turn a saved file into a cancelled one.
                                entry.name = saved
                                    .path
                                    .file_name()
                                    .unwrap_or_default()
                                    .to_string_lossy()
                                    .into_owned();
                                entry.path = Some(saved.path);
                                entry.bytes = saved.bytes;
                                entry.total = Some(saved.bytes);
                                entry.status = Status::Complete;
                            }
                            Err(_) if worker.cancel.load(Ordering::Relaxed) => {
                                entry.status = Status::Cancelled
                            }
                            Err(error) => entry.status = Status::Failed(error),
                        }
                        completed.push(worker.id);
                        break;
                    }
                }
            }
        }
        for id in completed {
            if let Some(index) = self.workers.iter().position(|worker| worker.id == id) {
                let mut worker = self.workers.swap_remove(index);
                if let Some(thread) = worker.thread.take() {
                    let _ = thread.join();
                }
            }
        }
        changed
    }
}

impl Drop for Manager {
    fn drop(&mut self) {
        for worker in &self.workers {
            worker.cancel.store(true, Ordering::Relaxed);
        }
        let handles: Vec<_> = self
            .workers
            .drain(..)
            .filter_map(|mut worker| worker.thread.take())
            .collect();
        // Receivers are now disconnected. Wait for worker guards to remove their
        // partial files before the application process exits.
        for handle in handles {
            let _ = handle.join();
        }
    }
}

fn validate_source(location: &Location) -> Result<(), String> {
    match (&location.url, &location.path) {
        (Some(_), None) => Ok(()),
        (None, Some(path)) if path.is_absolute() => Ok(()),
        _ => Err("Downloads require an HTTP(S) address or an absolute local file.".into()),
    }
}

fn validate_response(response: &http::Response) -> Result<(), String> {
    if !(200..300).contains(&response.status) {
        return Err(format!(
            "The server returned HTTP {}; no file was saved.",
            response.status
        ));
    }
    if response.status == 206 {
        return Err(
            "An unsolicited partial HTTP response cannot be saved as a complete download.".into(),
        );
    }
    if matches!(response.status, 204 | 205) {
        return Err(format!(
            "HTTP {} supplied no download representation; no file was saved.",
            response.status
        ));
    }
    if response.body.len() > MAX_DOWNLOAD_BYTES {
        return Err("Downloads are limited to 32 MiB in this build.".into());
    }
    Ok(())
}

fn web_location(url: crate::url::HttpUrl) -> Location {
    Location {
        path: None,
        url: Some(url),
        fragment: None,
        root: None,
    }
}

fn check_cancel(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Relaxed) {
        Err("Download cancelled.".into())
    } else {
        Ok(())
    }
}

fn perform(
    task: Task,
    folder: &Path,
    folder_guard: Option<&File>,
    cancel: &Arc<AtomicBool>,
    trust: &trust::Store,
    send: &mpsc::SyncSender<Update>,
    wake: &Wake,
) -> Result<Saved, String> {
    check_cancel(cancel)?;
    match task {
        Task::Request(location, suggested) if location.url.is_none() => {
            let path = location
                .path
                .as_ref()
                .ok_or("The download source has no file path.")?;
            let metadata = fs::symlink_metadata(path)
                .map_err(|e| format!("Cannot read the source file: {e}"))?;
            if is_link(&metadata) || !metadata.is_file() {
                return Err(
                    "A local download must be a regular file, not a link or device.".into(),
                );
            }
            let canonical = fs::canonicalize(path)
                .map_err(|e| format!("Cannot resolve the source file: {e}"))?;
            let canonical_root = location.root.as_ref().map(|root| {
                fs::canonicalize(root)
                    .map_err(|e| format!("Cannot resolve the source folder: {e}"))
            }).transpose()?;
            if let Some(root) = &canonical_root {
                if !canonical.starts_with(root) {
                    return Err(
                        "The local download is outside the document's content folder.".into(),
                    );
                }
            }
            if metadata.len() > MAX_DOWNLOAD_BYTES as u64 {
                return Err("Downloads are limited to 32 MiB in this build.".into());
            }
            // Bind the authority check to the handle actually read. The path can
            // change after symlink_metadata/canonicalize and before it is opened.
            let (file, length) = open_local_source(&canonical, canonical_root.as_deref())?;
            let name = proposed_filename(&location, suggested.as_deref(), None, None);
            let _ = send.try_send(Update::Ready {
                name: name.clone(),
                source: location.display(),
                total: length,
            });
            wake();
            #[cfg(windows)]
            let source_zone = read_local_zone(&file, &canonical)?;
            #[cfg(not(windows))]
            let source_zone: Option<Vec<u8>> = None;
            save_reader_guarded(file, folder, folder_guard, &name, source_zone.as_deref(), cancel, send, wake)
        }
        Task::Request(location, suggested) => {
            let url = location
                .url
                .as_ref()
                .ok_or("The download has no web address.")?;
            let response = http::fetch_request(
                url,
                &http::Request::Get,
                MAX_DOWNLOAD_BYTES,
                None,
                cancel,
                trust,
                http::FetchMode::Normal,
            )?;
            save_response(
                response,
                suggested.as_deref(),
                folder,
                folder_guard,
                cancel,
                send,
                wake,
            )
        }
        Task::Received(response) => {
            save_response(response, None, folder, folder_guard, cancel, send, wake)
        }
    }
}

fn open_local_source(path: &Path, root: Option<&Path>) -> Result<(File, u64), String> {
    #[cfg(windows)]
    let file = {
        use std::os::windows::fs::OpenOptionsExt;
        // Open the final entry itself, so a swapped symlink cannot silently
        // redirect the read. Ancestor redirection is checked by handle below.
        let mut options = OpenOptions::new();
        options.read(true).custom_flags(0x0020_0000); // FILE_FLAG_OPEN_REPARSE_POINT
        options.open(path)
    };
    #[cfg(not(windows))]
    let file = File::open(path);
    let file = file.map_err(|e| format!("Cannot open the source file: {e}"))?;
    let metadata = file.metadata().map_err(|e| format!("Cannot inspect the opened source: {e}"))?;
    if is_link(&metadata) || !metadata.is_file() {
        return Err("The opened source changed to a link or non-regular file.".into());
    }
    if metadata.len() > MAX_DOWNLOAD_BYTES as u64 {
        return Err("Downloads are limited to 32 MiB in this build.".into());
    }
    // On Windows, bind the opened handle to the exact canonical file that
    // passed the pre-open check. Root containment alone can accept another
    // file within that root after an ancestor directory changes.
    let opened = if cfg!(windows) || root.is_some() {
        Some(opened_source_path(&file, path)?)
    } else {
        None
    };
    #[cfg(windows)]
    if opened.as_deref() != Some(path) {
        return Err("The opened local download source path changed before reading.".into());
    }
    if let Some(root) = root {
        if !opened.as_ref().unwrap().starts_with(root) {
            return Err("The opened local download is outside the document's content folder.".into());
        }
    }
    Ok((file, metadata.len()))
}

#[cfg(windows)]
fn check_named_local_source_identity(source: &File, path: &Path) -> Result<(), String> {
    use std::os::windows::fs::OpenOptionsExt;
    let mut options = OpenOptions::new();
    options.access_mode(0x80).custom_flags(0x0020_0000); // FILE_READ_ATTRIBUTES | OPEN_REPARSE_POINT
    let named = options.open(path).map_err(|e| format!("Cannot inspect the named local source: {e}"))?;
    let metadata = named.metadata().map_err(|e| format!("Cannot inspect the named local source: {e}"))?;
    if is_link(&metadata) || !metadata.is_file() || file_identity(source)? != file_identity(&named)? {
        return Err("The local source changed while its Windows origin metadata was checked.".into());
    }
    Ok(())
}

#[cfg(windows)]
fn read_local_zone(source: &File, path: &Path) -> Result<Option<Vec<u8>>, String> {
    check_named_local_source_identity(source, path)?;
    let mut stream_name = path.as_os_str().to_os_string();
    stream_name.push(":Zone.Identifier");
    let stream = match File::open(PathBuf::from(stream_name)) {
        Ok(stream) => stream,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            check_named_local_source_identity(source, path)?;
            return Ok(None);
        }
        Err(error) => return Err(format!("Cannot inspect local source Internet-zone metadata: {error}")),
    };
    if file_identity(source)? != file_identity(&stream)? {
        return Err("The local source Internet-zone stream belongs to another file.".into());
    }
    let mut bytes = Vec::new();
    stream.take((MAX_ZONE_METADATA_BYTES + 1) as u64).read_to_end(&mut bytes)
        .map_err(|error| format!("Cannot read local source Internet-zone metadata: {error}"))?;
    if bytes.len() > MAX_ZONE_METADATA_BYTES {
        return Err("The local source Internet-zone metadata exceeds 64 KiB.".into());
    }
    check_named_local_source_identity(source, path)?;
    Ok(Some(bytes))
}

#[cfg(windows)]
fn opened_source_path(file: &File, _path: &Path) -> Result<PathBuf, String> {
    use std::ffi::{c_void, OsString};
    use std::os::windows::ffi::OsStringExt;
    use std::os::windows::io::AsRawHandle;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetFinalPathNameByHandleW(
            file: *mut c_void,
            path: *mut u16,
            length: u32,
            flags: u32,
        ) -> u32;
    }
    let mut path = vec![0u16; 512];
    loop {
        // FILE_NAME_NORMALIZED | VOLUME_NAME_DOS matches fs::canonicalize's
        // verbatim drive path on Windows. A failed query refuses the download.
        let length = unsafe {
            GetFinalPathNameByHandleW(file.as_raw_handle(), path.as_mut_ptr(), path.len() as u32, 0)
        } as usize;
        if length == 0 {
            return Err(format!("Cannot resolve the opened source: {}", std::io::Error::last_os_error()));
        }
        if length < path.len() {
            return Ok(PathBuf::from(OsString::from_wide(&path[..length])));
        }
        if length > 32768 {
            return Err("The opened source path is too long.".into());
        }
        path.resize(length + 1, 0);
    }
}

#[cfg(not(windows))]
fn opened_source_path(_file: &File, path: &Path) -> Result<PathBuf, String> {
    fs::canonicalize(path).map_err(|e| format!("Cannot resolve the opened source: {e}"))
}

fn save_response(
    response: http::Response,
    suggested: Option<&str>,
    folder: &Path,
    folder_guard: Option<&File>,
    cancel: &AtomicBool,
    send: &mpsc::SyncSender<Update>,
    wake: &Wake,
) -> Result<Saved, String> {
    check_cancel(cancel)?;
    validate_response(&response)?;
    let location = web_location(response.url.clone());
    let name = proposed_filename(
        &location,
        suggested,
        unambiguous_disposition(&response.headers),
        http::response_content_type(&response.headers),
    );
    let _ = send.try_send(Update::Ready {
        name: name.clone(),
        source: response.url.display(),
        total: response.body.len() as u64,
    });
    wake();
    save_reader_guarded(response.body.as_slice(), folder, folder_guard, &name, Some(INTERNET_ZONE_MARKER), cancel, send, wake)
}

struct Partial {
    path: PathBuf,
    file: Option<File>,
    published: bool,
}
impl Drop for Partial {
    fn drop(&mut self) {
        #[cfg(windows)]
        {
            // Keep the owned file handle until the outcome is known. A failed
            // transfer may leave a foreign file at the old staging pathname.
            if let Some(file) = self.file.take() {
                if !self.published {
                    let _ = remove_owned_partial(&file);
                }
            }
        }
        #[cfg(not(windows))]
        {
            drop(self.file.take());
            // Non-Windows publication creates a second hard link; remove the
            // staging link on either outcome.
            let _ = fs::remove_file(&self.path);
        }
    }
}

#[cfg(windows)]
fn remove_owned_partial(file: &File) -> std::io::Result<()> {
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
    // FileDispositionInfo (4) marks this opened file, never a later occupant
    // of the staging pathname. The handle was created with DELETE access.
    let done = unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            4,
            (&delete_file as *const i32).cast(),
            std::mem::size_of_val(&delete_file) as u32,
        )
    };
    if done == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn finish_published(mut partial: Partial, path: PathBuf, bytes: u64) -> Result<Saved, String> {
    #[cfg(windows)]
    check_published_identity(&partial, &path, bytes)?;
    partial.published = true;
    drop(partial);
    Ok(Saved { path, bytes })
}

#[cfg(windows)]
fn check_published_identity(partial: &Partial, path: &Path, expected_bytes: u64) -> Result<(), String> {
    use std::os::windows::fs::OpenOptionsExt;
    let owned = partial.file.as_ref()
        .ok_or("The download handle was closed before completion.")?;
    let mut options = OpenOptions::new();
    options.access_mode(0x80).custom_flags(0x0020_0000); // FILE_READ_ATTRIBUTES | OPEN_REPARSE_POINT
    let named = options.open(path)
        .map_err(|e| format!("Cannot inspect the published download: {e}"))?;
    let metadata = named.metadata()
        .map_err(|e| format!("Cannot inspect the published download: {e}"))?;
    if is_link(&metadata) || !metadata.is_file() || metadata.len() != expected_bytes
        || file_identity(owned)? != file_identity(&named)?
    {
        return Err("The published download path no longer names the browser-owned file.".into());
    }
    Ok(())
}

#[cfg(windows)]
fn file_identity(file: &File) -> Result<(u32, u64), String> {
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle;
    #[repr(C)]
    #[derive(Default)]
    struct FileInformation {
        attributes: u32,
        creation_time: [u32; 2],
        access_time: [u32; 2],
        write_time: [u32; 2],
        volume_serial: u32,
        size_high: u32,
        size_low: u32,
        links: u32,
        index_high: u32,
        index_low: u32,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetFileInformationByHandle(file: *mut c_void, information: *mut FileInformation) -> i32;
    }
    let mut information = FileInformation::default();
    let done = unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut information) };
    if done == 0 {
        return Err(format!("Cannot identify the partial download: {}", std::io::Error::last_os_error()));
    }
    Ok((
        information.volume_serial,
        ((information.index_high as u64) << 32) | information.index_low as u64,
    ))
}

#[cfg(windows)]
fn check_partial_identity(partial: &Partial, expected_bytes: u64) -> Result<(), String> {
    use std::os::windows::fs::OpenOptionsExt;
    let owned = partial
        .file
        .as_ref()
        .ok_or("The partial download handle was closed before publication.")?;
    let mut options = OpenOptions::new();
    // FILE_READ_ATTRIBUTES | FILE_FLAG_OPEN_REPARSE_POINT: inspect the entry
    // itself without requiring permission to read its content.
    options.access_mode(0x80).custom_flags(0x0020_0000);
    let named = options
        .open(&partial.path)
        .map_err(|e| format!("Cannot open the named partial download: {e}"))?;
    let metadata = named
        .metadata()
        .map_err(|e| format!("Cannot inspect the named partial download: {e}"))?;
    if is_link(&metadata) || !metadata.is_file() || metadata.len() != expected_bytes {
        return Err("The partial download changed before it could be published.".into());
    }
    if file_identity(owned)? != file_identity(&named)? {
        return Err("The partial download no longer names the opened file.".into());
    }
    Ok(())
}

#[cfg(windows)]
fn mark_zone(partial: &Partial, expected_bytes: u64, zone: &[u8]) -> Result<(), String> {
    // Windows uses this stream for downloaded-file safety decisions. Create it
    // on the owned stage before the handle-based rename can publish the file.
    check_partial_identity(partial, expected_bytes)?;
    let mut stream_name = partial.path.as_os_str().to_os_string();
    stream_name.push(":Zone.Identifier");
    let stream_path = PathBuf::from(stream_name);
    let mut stream = OpenOptions::new().write(true).create_new(true).open(&stream_path)
        .map_err(|error| format!("Cannot preserve Windows Internet-zone metadata on the download: {error}"))?;
    stream.write_all(zone).and_then(|()| stream.sync_all())
        .map_err(|error| format!("Cannot finish Windows Internet-zone metadata for the download: {error}"))?;
    drop(stream);
    verify_zone(&partial.path, zone)?;
    check_partial_identity(partial, expected_bytes)
}

#[cfg(windows)]
fn verify_zone(path: &Path, zone: &[u8]) -> Result<(), String> {
    let mut stream_name = path.as_os_str().to_os_string();
    stream_name.push(":Zone.Identifier");
    let verified = File::open(PathBuf::from(stream_name))
        .and_then(|mut stream| {
            let mut marker = vec![0u8; zone.len()];
            stream.read_exact(&mut marker)?;
            let mut extra = [0u8; 1];
            Ok(marker == zone && stream.read(&mut extra)? == 0)
        })
        .unwrap_or(false);
    if !verified {
        return Err("Windows could not verify the download's Internet-zone metadata.".into());
    }
    Ok(())
}

#[cfg(all(windows, test))]
fn verify_internet_zone(path: &Path) -> Result<(), String> {
    verify_zone(path, INTERNET_ZONE_MARKER)
}

#[cfg(test)]
fn save_reader(
    reader: impl Read,
    folder: &Path,
    name: &str,
    cancel: &AtomicBool,
    send: &mpsc::SyncSender<Update>,
    wake: &Wake,
) -> Result<Saved, String> {
    save_reader_guarded(reader, folder, None, name, None, cancel, send, wake)
}

fn save_reader_guarded(
    mut reader: impl Read,
    folder: &Path,
    folder_guard: Option<&File>,
    name: &str,
    zone: Option<&[u8]>,
    cancel: &AtomicBool,
    send: &mpsc::SyncSender<Update>,
    wake: &Wake,
) -> Result<Saved, String> {
    check_cancel(cancel)?;
    // Recheck the folder before both staging and publication. Server-supplied
    // names are always reduced to one safe component; they cannot choose paths.
    check_folder(folder, false)?;
    let mut nonce = [0u8; 16];
    random::fill(&mut nonce)?;
    let token: String = nonce.iter().map(|byte| format!("{byte:02x}")).collect();
    let partial_path = folder.join(format!(".chezcat-{token}.part"));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.access_mode(0x4001_0000); // GENERIC_WRITE | DELETE
        options.share_mode(0x5); // FILE_SHARE_READ | FILE_SHARE_DELETE
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(&partial_path).map_err(|e| {
        format!(
            "Cannot create a partial download in {}: {e}",
            folder.display()
        )
    })?;
    let mut partial = Partial {
        path: partial_path,
        file: Some(file),
        published: false,
    };
    #[cfg(windows)]
    if let Some(selected) = folder_guard {
        check_folder_identity(folder, selected)?;
    }
    #[cfg(not(windows))]
    let _ = folder_guard;
    let mut buffer = [0u8; 64 * 1024];
    let mut count = 0u64;
    let mut reported = 0u64;
    loop {
        check_cancel(cancel)?;
        let size = reader
            .read(&mut buffer)
            .map_err(|e| format!("Cannot read download bytes: {e}"))?;
        if size == 0 {
            break;
        }
        count = count
            .checked_add(size as u64)
            .ok_or("The download size overflowed.")?;
        if count > MAX_DOWNLOAD_BYTES as u64 {
            return Err("Downloads are limited to 32 MiB in this build.".into());
        }
        partial
            .file
            .as_mut()
            .unwrap()
            .write_all(&buffer[..size])
            .map_err(|e| format!("Cannot save download bytes: {e}"))?;
        if count.saturating_sub(reported) >= 256 * 1024 {
            let _ = send.try_send(Update::Written(count));
            reported = count;
            wake();
        }
    }
    partial
        .file
        .as_ref()
        .unwrap()
        .sync_all()
        .map_err(|e| format!("Cannot finish the download file: {e}"))?;
    #[cfg(not(windows))]
    drop(partial.file.take());
    check_cancel(cancel)?;
    #[cfg(windows)]
    if let Some(zone) = zone {
        mark_zone(&partial, count, zone)?;
    }
    #[cfg(not(windows))]
    let _ = zone;
    check_folder(folder, false)?;
    #[cfg(windows)]
    if let Some(selected) = folder_guard {
        check_folder_identity(folder, selected)?;
    }
    let metadata = fs::symlink_metadata(&partial.path)
        .map_err(|e| format!("The partial download disappeared: {e}"))?;
    if is_link(&metadata) || !metadata.is_file() || metadata.len() != count {
        return Err("The partial download changed before it could be published.".into());
    }
    let name = sanitize_filename(name);
    for index in 0..MAX_COLLISIONS {
        check_cancel(cancel)?;
        let path = folder.join(collision_name(&name, index));
        #[cfg(windows)]
        check_partial_identity(&partial, count)?;
        // Publication never opts into overwriting an existing path, including
        // symlinks. The usual std::fs::rename would replace existing files.
        match publish_no_replace(&partial, &path) {
            Ok(()) => {
                #[cfg(windows)]
                if let Some(zone) = zone {
                    verify_zone(&path, zone)?;
                }
                return finish_published(partial, path, count);
            },
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(format!("Cannot publish the download without overwriting another file: {error}. Choose another local download folder.")),
        }
    }
    Err("Too many downloads already use that filename. Choose another download folder.".into())
}

#[cfg(not(windows))]
fn publish_no_replace(partial: &Partial, final_path: &Path) -> std::io::Result<()> {
    // Hard-link insertion is atomic and fails for every existing directory
    // entry. The guard removes the staging link after successful publication.
    fs::hard_link(&partial.path, final_path)
}

#[cfg(windows)]
fn publish_no_replace(partial: &Partial, final_path: &Path) -> std::io::Result<()> {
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
            file: *mut c_void,
            class: i32,
            information: *const c_void,
            length: u32,
        ) -> i32;
    }
    let file = partial.file.as_ref().ok_or_else(|| {
        std::io::Error::other("The partial download handle was closed before publication.")
    })?;
    let destination: Vec<u16> = final_path.as_os_str().encode_wide().chain(Some(0)).collect();
    let name_bytes = (destination.len() - 1) * std::mem::size_of::<u16>();
    let offset = std::mem::offset_of!(FileRenameInfo, file_name);
    let buffer_bytes = offset + destination.len() * std::mem::size_of::<u16>();
    // u64 storage supplies the pointer alignment required by FILE_RENAME_INFO.
    let mut buffer = vec![0u64; buffer_bytes.div_ceil(std::mem::size_of::<u64>())];
    let info = buffer.as_mut_ptr().cast::<FileRenameInfo>();
    unsafe {
        (*info).replace_if_exists = 0;
        (*info).root_directory = std::ptr::null_mut();
        (*info).file_name_length = name_bytes as u32;
        std::ptr::copy_nonoverlapping(
            destination.as_ptr(),
            std::ptr::addr_of_mut!((*info).file_name).cast::<u16>(),
            destination.len(),
        );
    }
    // FileRenameInfo (3) names the already-open browser-owned file, even if
    // its old pathname was replaced after the identity check. Never replace
    // an existing destination, including a symlink.
    let moved = unsafe {
        SetFileInformationByHandle(file.as_raw_handle(), 3, info.cast(), buffer_bytes as u32)
    };
    if moved != 0 {
        return Ok(());
    }
    let error = std::io::Error::last_os_error();
    if matches!(error.raw_os_error(), Some(80 | 183)) || fs::symlink_metadata(final_path).is_ok() {
        Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "A path with this name already exists.",
        ))
    } else {
        Err(error)
    }
}

/// A configured folder is an explicit local absolute directory. This check is
/// non-mutating so Settings can validate a draft without creating directories.
pub fn validate_folder(path: &Path) -> Result<(), String> {
    if !path.is_absolute() || path.as_os_str().is_empty() {
        return Err("Choose an absolute download folder path.".into());
    }
    if path.as_os_str().to_string_lossy().len() > 4096
        || path
            .as_os_str()
            .to_string_lossy()
            .chars()
            .any(char::is_control)
    {
        return Err("The download folder path is too long or contains control characters.".into());
    }
    for part in path.components() {
        match part {
            Component::ParentDir => {
                return Err("The download folder cannot contain '..' path components.".into())
            }
            #[cfg(windows)]
            Component::Prefix(prefix)
                if !matches!(
                    prefix.kind(),
                    std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)
                ) =>
            {
                return Err(
                    "Choose a local drive folder, not a network or device namespace.".into(),
                );
            }
            Component::Normal(name) => {
                let value = name.to_string_lossy();
                if value.contains(':') || value.ends_with([' ', '.']) || reserved_name(&value) {
                    return Err("The download folder contains an unsafe path component.".into());
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Creates missing directories only in response to an explicit download/folder
/// action. Existing links and Windows reparse points are never followed.
pub fn prepare_folder(path: &Path) -> Result<PathBuf, String> {
    check_folder(path, true)?;
    fs::canonicalize(path).map_err(|e| format!("Cannot resolve the download folder: {e}"))
}

fn select_folder(path: &Path) -> Result<(PathBuf, Option<File>), String> {
    let folder = prepare_folder(path)?;
    #[cfg(windows)]
    let guard = Some(guard_folder(&folder)?);
    #[cfg(not(windows))]
    let guard = None;
    Ok((folder, guard))
}

#[cfg(windows)]
fn guard_folder(folder: &Path) -> Result<File, String> {
    use std::os::windows::fs::OpenOptionsExt;

    let mut options = OpenOptions::new();
    // Keep an identity for the directory selected at launch. An open
    // directory handle alone does not prevent its pathname from being moved.
    options
        .read(true)
        .access_mode(0x80) // FILE_READ_ATTRIBUTES
        .share_mode(0x7) // FILE_SHARE_READ | WRITE | DELETE
        .custom_flags(0x0220_0000); // BACKUP_SEMANTICS | OPEN_REPARSE_POINT
    let guard = options
        .open(folder)
        .map_err(|e| format!("Cannot guard the selected download folder: {e}"))?;
    let metadata = guard
        .metadata()
        .map_err(|e| format!("Cannot inspect the selected download folder: {e}"))?;
    if is_link(&metadata) || !metadata.is_dir() {
        return Err("The selected download folder is not a real directory.".into());
    }
    // Reject a reparse point or non-directory on the current pathname.
    check_folder(folder, false)?;
    Ok(guard)
}

#[cfg(windows)]
fn check_folder_identity(folder: &Path, selected: &File) -> Result<(), String> {
    let named = guard_folder(folder)?;
    if file_identity(selected)? != file_identity(&named)? {
        return Err("The selected download folder changed before saving.".into());
    }
    Ok(())
}

fn check_folder(path: &Path, create: bool) -> Result<(), String> {
    validate_folder(path)?;
    let mut current = PathBuf::new();
    for part in path.components() {
        current.push(part.as_os_str());
        if matches!(part, Component::Prefix(_) | Component::CurDir) {
            continue;
        }
        let metadata = match fs::symlink_metadata(&current) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound && create => {
                match fs::create_dir(&current) {
                    Ok(()) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(error) => {
                        return Err(format!(
                            "Cannot create download folder {}: {error}",
                            current.display()
                        ))
                    }
                }
                fs::symlink_metadata(&current).map_err(|e| {
                    format!("Cannot inspect download folder {}: {e}", current.display())
                })?
            }
            Err(error) => {
                return Err(format!(
                    "Cannot inspect download folder {}: {error}",
                    current.display()
                ))
            }
        };
        if is_link(&metadata) || !metadata.is_dir() {
            return Err(format!(
                "The download folder must use real directories, not links, junctions, or files: {}",
                current.display()
            ));
        }
    }
    Ok(())
}

fn is_link(metadata: &fs::Metadata) -> bool {
    if metadata.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    false
}

pub fn default_folder() -> Result<PathBuf, String> {
    #[cfg(windows)]
    let result = windows_default_folder(windows_downloads_folder, || std::env::var_os("USERPROFILE"));
    #[cfg(not(windows))]
    let result = choose_default_folder(None, std::env::var_os("HOME"));
    result
}

#[cfg(windows)]
fn windows_default_folder(
    query: impl FnOnce(u32) -> Option<PathBuf>,
    profile: impl FnOnce() -> Option<std::ffi::OsString>,
) -> Result<PathBuf, String> {
    // No CREATE flag. DONT_VERIFY avoids probing a redirected network
    // destination before local-directory validation rejects it.
    const KF_FLAG_DONT_VERIFY: u32 = 0x4000;
    choose_default_folder(query(KF_FLAG_DONT_VERIFY), profile())
}

fn choose_default_folder(
    known: Option<PathBuf>,
    user: Option<std::ffi::OsString>,
) -> Result<PathBuf, String> {
    // Use the current Windows location, including a user relocation. An unsafe
    // configured system path is an error, not permission to save somewhere else.
    let path = known
        .or_else(|| user.map(|path| PathBuf::from(path).join("Downloads")))
        .ok_or("No user folder is available. Set an absolute download folder in Settings.")?;
    validate_folder(&path)?;
    Ok(path)
}

#[cfg(windows)]
fn windows_downloads_folder(flags: u32) -> Option<PathBuf> {
    use std::ffi::{c_void, OsString};
    use std::os::windows::ffi::OsStringExt;

    #[repr(C)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }
    // Microsoft KNOWNFOLDERID: FOLDERID_Downloads.
    // https://learn.microsoft.com/windows/win32/shell/knownfolderid
    const DOWNLOADS: Guid = Guid {
        data1: 0x374de290,
        data2: 0x123f,
        data3: 0x4565,
        data4: [0x91, 0x64, 0x39, 0xc4, 0x92, 0x5e, 0x46, 0x7b],
    };
    const COINIT_APARTMENTTHREADED: u32 = 2;
    const RPC_E_CHANGED_MODE: i32 = 0x80010106u32 as i32;

    #[link(name = "shell32")]
    extern "system" {
        fn SHGetKnownFolderPath(
            folder: *const Guid,
            flags: u32,
            token: *mut c_void,
            path: *mut *mut u16,
        ) -> i32;
    }
    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(reserved: *mut c_void, mode: u32) -> i32;
        fn CoUninitialize();
        fn CoTaskMemFree(memory: *mut c_void);
    }
    struct ComInitialization(bool);
    impl Drop for ComInitialization {
        fn drop(&mut self) {
            if self.0 {
                // Balance S_OK and S_FALSE, never a failed initialization.
                unsafe { CoUninitialize() };
            }
        }
    }
    struct ShellPath(*mut u16);
    impl Drop for ShellPath {
        fn drop(&mut self) {
            // The Shell owns this allocation's format. Free it even when
            // SHGetKnownFolderPath fails; CoTaskMemFree also accepts null.
            unsafe { CoTaskMemFree(self.0.cast()) };
        }
    }

    let initialized = unsafe { CoInitializeEx(std::ptr::null_mut(), COINIT_APARTMENTTHREADED) };
    if initialized < 0 && initialized != RPC_E_CHANGED_MODE {
        return None;
    }
    // RPC_E_CHANGED_MODE means the caller already initialized another apartment.
    let _com = ComInitialization(initialized >= 0);
    let mut path = ShellPath(std::ptr::null_mut());
    let result =
        unsafe { SHGetKnownFolderPath(&DOWNLOADS, flags, std::ptr::null_mut(), &mut path.0) };
    if result < 0 || path.0.is_null() {
        return None;
    }
    // A successful Shell result is a null-terminated UTF-16 string. Bound the
    // scan to the Windows path ceiling, then apply our stricter folder limits.
    let length = (0..32768).find(|&index| unsafe { *path.0.add(index) == 0 })?;
    let units = unsafe { std::slice::from_raw_parts(path.0, length) };
    Some(PathBuf::from(OsString::from_wide(units)))
}

/// A repeated Content-Disposition has no unambiguous download order or name.
/// Ignore its advisory value rather than trusting whichever field arrived first.
pub(crate) fn unambiguous_disposition(headers: &[(String, String)]) -> Option<&str> {
    let mut fields = headers
        .iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case("content-disposition"));
    let (_, value) = fields.next()?;
    fields.next().is_none().then_some(value.as_str())
}

/// A malformed or ambiguous disposition cannot order an automatic download.
/// Explicit user saves still work and use only a validated advisory name.
pub fn is_attachment(value: &str) -> bool {
    parse_disposition(value).is_some_and(|parsed| parsed.attachment)
}

fn proposed_filename(
    location: &Location,
    suggested: Option<&str>,
    disposition: Option<&str>,
    mime: Option<&str>,
) -> String {
    if let Some(name) = disposition.and_then(disposition_filename) {
        return sanitize_filename(&name);
    }
    if let Some(name) = suggested.filter(|name| !name.trim().is_empty()) {
        return sanitize_filename(name);
    }
    if let Some(path) = &location.path {
        if let Some(name) = path.file_name().and_then(|name| name.to_str()) {
            return sanitize_filename(name);
        }
    }
    if let Some(url) = &location.url {
        if let Some(name) = url.path.rsplit('/').next().filter(|name| !name.is_empty()) {
            if let Some(decoded) =
                percent_bytes(name).and_then(|value| String::from_utf8(value).ok())
            {
                return sanitize_filename(&decoded);
            }
            return sanitize_filename(name);
        }
    }
    let extension = match mime
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "text/html" => "html",
        "text/plain" => "txt",
        "text/css" => "css",
        "application/json" => "json",
        "application/pdf" => "pdf",
        "application/zip" => "zip",
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/svg+xml" => "svg",
        "image/avif" => "avif",
        "video/mp4" => "mp4",
        "audio/mpeg" => "mp3",
        _ => "bin",
    };
    format!("download.{extension}")
}

/// Original small RFC 6266/8187 parser. Both automatic attachment routing
/// and advisory filename selection use the same structural validity decision.
/// A malformed extended filename may still recover to a valid plain filename.
/// Extended values support UTF-8 and the older ISO-8859-1 form from RFC 5987.
struct ParsedDisposition {
    attachment: bool,
    filename: Option<String>,
}

pub fn disposition_filename(value: &str) -> Option<String> {
    parse_disposition(value)?.filename
}

fn parse_disposition(value: &str) -> Option<ParsedDisposition> {
    if value.len() > MAX_HEADER_BYTES || value.bytes().any(|b| b < 0x20 && b != b'\t') {
        return None;
    }
    let bytes = value.as_bytes();
    let first_parameter = bytes.iter().position(|b| *b == b';');
    let kind = value[..first_parameter.unwrap_or(value.len())].trim_matches([' ', '\t']);
    if kind.is_empty() || !kind.bytes().all(token) {
        return None;
    }
    let attachment = kind.eq_ignore_ascii_case("attachment");
    let Some(mut i) = first_parameter else {
        return Some(ParsedDisposition { attachment, filename: None });
    };
    let mut plain = None;
    let mut extended = None;
    let mut seen = std::collections::HashSet::new();
    while i < bytes.len() {
        if bytes[i] != b';' {
            return None;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let start = i;
        while i < bytes.len() && token(bytes[i]) {
            i += 1;
        }
        if start == i {
            return None;
        }
        let key = &value[start..i];
        if !seen.insert(key.to_ascii_lowercase()) {
            return None;
        }
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if bytes.get(i) != Some(&b'=') {
            return None;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let mut quoted = false;
        let parameter = if bytes.get(i) == Some(&b'"') {
            quoted = true;
            i += 1;
            let mut result = Vec::new();
            let mut closed = false;
            while i < bytes.len() {
                match bytes[i] {
                    b'"' => {
                        i += 1;
                        closed = true;
                        break;
                    }
                    b'\\' => {
                        i += 1;
                        let escaped = *bytes.get(i)?;
                        // HTTP quoted-pair escapes only one following byte.
                        result.push(escaped);
                        i += 1;
                    }
                    byte => {
                        result.push(byte);
                        i += 1;
                    }
                }
            }
            if !closed {
                return None;
            }
            String::from_utf8(result).ok()?
        } else {
            let start = i;
            while i < bytes.len() && token(bytes[i]) {
                i += 1;
            }
            if start == i {
                return None;
            }
            value[start..i].to_owned()
        };
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < bytes.len() && bytes[i] != b';' {
            return None;
        }
        if key.eq_ignore_ascii_case("filename") {
            plain = Some(parameter);
        } else if key.eq_ignore_ascii_case("filename*") && !quoted {
            extended = extended_filename(&parameter);
        }
    }
    Some(ParsedDisposition {
        attachment,
        filename: extended.or(plain).filter(|name| !name.trim().is_empty()),
    })
}

fn token(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte)
}

fn extended_filename(value: &str) -> Option<String> {
    let mut pieces = value.splitn(3, '\'');
    let charset = pieces.next()?;
    let language = pieces.next()?;
    if !language
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return None;
    }
    let encoded = pieces.next()?;
    if !encoded
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"!#$&+-.^_`|~%".contains(&b))
    {
        return None;
    }
    let bytes = percent_bytes(encoded)?;
    if charset.eq_ignore_ascii_case("utf-8") {
        String::from_utf8(bytes).ok()
    } else if charset.eq_ignore_ascii_case("iso-8859-1") {
        Some(bytes.into_iter().map(char::from).collect())
    } else {
        None
    }
}

fn percent_bytes(value: &str) -> Option<Vec<u8>> {
    let mut result = Vec::with_capacity(value.len());
    let bytes = value.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let high = char::from(*bytes.get(i + 1)?).to_digit(16)?;
            let low = char::from(*bytes.get(i + 2)?).to_digit(16)?;
            result.push(((high << 4) | low) as u8);
            i += 3;
        } else {
            result.push(bytes[i]);
            i += 1;
        }
    }
    Some(result)
}

/// Names are advisory only: directory segments are discarded, unsafe characters
/// replaced, control/bidi formatting removed, and Windows device aliases avoided
/// on every host so a download stays safe when copied between platforms.
pub fn sanitize_filename(value: &str) -> String {
    let basename = value.rsplit(['/', '\\']).next().unwrap_or("");
    let mut name = String::new();
    for character in basename.chars() {
        if character.is_control()
            // U+2028 and U+2029 force visual line or paragraph breaks.
            || matches!(character, '\u{2028}' | '\u{2029}')
            // U+061C is the remaining implicit bidi mark outside these ranges.
            || matches!(character, '\u{061c}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
        {
            continue;
        }
        let character = if "<>:\"|?*".contains(character) {
            '_'
        } else {
            character
        };
        if name.len() + character.len_utf8() > MAX_NAME_BYTES {
            break;
        }
        name.push(character);
    }
    name = name.trim_matches([' ', '.']).to_owned();
    if name.is_empty() || name == "~" {
        return "download.bin".into();
    }
    if reserved_name(&name) {
        name.insert(0, '_');
    }
    name
}

fn reserved_name(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CLOCK$" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|prefix| {
        stem.strip_prefix(prefix).is_some_and(|suffix| {
            matches!(
                suffix,
                "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    })
}

fn collision_name(name: &str, index: usize) -> String {
    if index == 0 {
        return name.to_owned();
    }
    match name.rsplit_once('.') {
        Some((base, extension)) if !base.is_empty() && extension.len() <= 20 => {
            format!("{base} ({index}).{extension}")
        }
        _ => format!("{name} ({index})"),
    }
}

#[cfg(test)]
#[path = "downloads_tests.rs"]
mod tests;
