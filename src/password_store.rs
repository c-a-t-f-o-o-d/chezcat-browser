//! Local, profile-bound credentials. Only browser UI owns this store.
//!
//! A random AES-256 key is wrapped for the Windows user, separately from the
//! encrypted records. Every committed snapshot uses a fresh 96-bit GCM nonce;
//! the complete envelope header is authenticated with the records. Temporary
//! files contain ciphertext only. Callers must require system authentication
//! before revealing, copying, editing an existing secret, or filling a page.

use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{compiler_fence, AtomicU64, Ordering};

const MAGIC: &[u8] = b"ChezCat password vault\0";
const VERSION: u32 = 1;
const FIXED_HEADER: usize = MAGIC.len() + 4 + 4 + 12;
// The payload bound is the existing AES-GCM implementation's supported size.
const MAX_PAYLOAD: usize = crate::crypto_aes_gcm::MAX_INPUT_BYTES;
const MAX_WRAPPED_KEY: usize = 64 * 1024;
const MAX_FILE: usize = FIXED_HEADER + MAX_WRAPPED_KEY + MAX_PAYLOAD + 16;

fn erase(bytes: &mut [u8]) {
    for byte in bytes {
        // Best effort for this owned allocation; this cannot erase copies made
        // by the OS, allocator, compiler, editor, or clipboard.
        unsafe { std::ptr::write_volatile(byte, 0) };
    }
    compiler_fence(Ordering::SeqCst);
}

/// Clear the entire owned allocation, including spare slots that may contain
/// bytes from an earlier, longer secret. Other copies remain outside this scope.
pub(crate) fn erase_vec(bytes: &mut Vec<u8>) {
    erase(bytes.as_mut_slice());
    for slot in bytes.spare_capacity_mut() {
        unsafe { std::ptr::write_volatile(slot.as_mut_ptr(), 0) };
    }
    compiler_fence(Ordering::SeqCst);
}

struct SecretBytes(Vec<u8>);

impl SecretBytes {
    fn text(&self) -> &str {
        // Construction and decoding validate every password as UTF-8.
        std::str::from_utf8(&self.0).expect("validated credential text")
    }

    fn duplicate(&self) -> Self {
        Self(self.0.clone())
    }
}

impl Drop for SecretBytes {
    fn drop(&mut self) {
        erase_vec(&mut self.0);
    }
}

struct SecretKey([u8; 32]);

impl Drop for SecretKey {
    fn drop(&mut self) {
        erase(&mut self.0);
    }
}

/// Metadata is available without exposing the secret. Deliberately no Debug or
/// public Clone implementation: diagnostics must never dump a credential.
pub struct Entry {
    pub id: u64,
    pub origin: String,
    pub username: String,
    password: SecretBytes,
}

impl Entry {
    fn duplicate(&self) -> Self {
        Self {
            id: self.id,
            origin: self.origin.clone(),
            username: self.username.clone(),
            password: self.password.duplicate(),
        }
    }
}

/// The vault is never constructed as an empty writable replacement on a load
/// error. Open errors belong to the UI and must remain visible until resolved.
pub struct Store {
    path: Option<PathBuf>,
    #[cfg(windows)]
    selected_parent: Option<PathBuf>,
    original: Option<Vec<u8>>,
    wrapped_key: Vec<u8>,
    key: Option<SecretKey>,
    next_id: u64,
    entries: Vec<Entry>,
}

impl Store {
    /// Bind to the selected profile's full filename, so separate profiles in
    /// one directory do not silently share credentials. Reads create nothing.
    pub fn open(profile_path: &Path) -> Result<Self, String> {
        let path = vault_path(profile_path)?;
        crate::profile::abandoned_save_files::remove_sibling_stages(&path);
        #[cfg(windows)]
        let selected_parent = Some(selected_vault_parent(path.parent().ok_or("The password vault has no parent folder.")?)?);
        let original = read_snapshot(&path)?;
        let (key, wrapped_key, next_id, entries) = match &original {
            Some(bytes) => {
                let loaded = decode_file(bytes, crate::password_security::unprotect_key)?;
                (Some(loaded.key), loaded.wrapped_key, loaded.next_id, loaded.entries)
            }
            None => (None, Vec::new(), 1, Vec::new()),
        };
        Ok(Self {
            path: Some(path),
            #[cfg(windows)]
            selected_parent,
            original, wrapped_key, key, next_id, entries,
        })
    }

    /// An explicit test fixture, never a fallback for unavailable protection.
    #[cfg(test)]
    pub fn memory() -> Self {
        Self {
            path: None,
            #[cfg(windows)]
            selected_parent: None,
            original: None,
            wrapped_key: Vec::new(),
            key: None,
            next_id: 1,
            entries: Vec::new(),
        }
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Check again after a native authentication prompt: another browser window
    /// may have changed this record while the user was authenticating.
    pub fn ensure_current(&self) -> Result<(), String> {
        #[cfg(test)]
        if self.path.is_none() { return Ok(()); }
        let path = self.path.as_ref().ok_or("Choose a local profile before using saved passwords.")?;
        if read_snapshot(path)? != self.original {
            return Err("Saved passwords changed in another window. Reopen Passwords before trying again.".into());
        }
        Ok(())
    }

    pub fn records(&self) -> &[Entry] {
        &self.entries
    }

    pub fn record(&self, id: u64) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.id == id)
    }

    /// Browser-UI callers must complete current-user authentication first.
    /// This method is not exposed to documents, script, diagnostics or URLs.
    pub fn password(&self, id: u64) -> Result<&str, String> {
        self.record(id)
            .map(|entry| entry.password.text())
            .ok_or_else(|| "This saved password no longer exists.".into())
    }

    pub fn matching_origin(&self, site: &str) -> Result<Vec<&Entry>, String> {
        let origin = canonical_origin(site)?;
        Ok(self.entries.iter().filter(|entry| entry.origin == origin).collect())
    }

    /// An explicit add for an existing origin/username updates that record.
    /// IDs are never reused, including after deleting the last record.
    /// The committed in-memory model changes only after persistence succeeds.
    pub fn upsert(
        &mut self,
        id: Option<u64>,
        site: &str,
        username: &str,
        password: &str,
    ) -> Result<u64, String> {
        let origin = canonical_origin(site)?;
        validate_credential(username, password)?;
        let existing = self.entries.iter().position(|entry| {
            entry.origin == origin && entry.username == username
        });
        let selected = match id {
            Some(id) => {
                let index = self.entries.iter().position(|entry| entry.id == id)
                    .ok_or("This saved password no longer exists.")?;
                if existing.is_some_and(|other| other != index) {
                    return Err("A password is already saved for that site and username.".into());
                }
                Some(index)
            }
            None => existing,
        };
        let mut next: Vec<_> = self.entries.iter().map(Entry::duplicate).collect();
        let (id, next_id) = match selected {
            Some(index) => {
                let id = next[index].id;
                next[index] = Entry {
                    id, origin, username: username.into(),
                    password: SecretBytes(password.as_bytes().to_vec()),
                };
                (id, self.next_id)
            }
            None => {
                let id = self.next_id;
                let next_id = id.checked_add(1).ok_or("Saved-password identity space is exhausted.")?;
                next.push(Entry {
                    id, origin, username: username.into(),
                    password: SecretBytes(password.as_bytes().to_vec()),
                });
                (id, next_id)
            }
        };
        self.commit(next_id, next)?;
        Ok(id)
    }

    pub fn remove(&mut self, id: u64) -> Result<(), String> {
        if self.record(id).is_none() {
            return Err("This saved password no longer exists.".into());
        }
        let next = self.entries.iter().filter(|entry| entry.id != id)
            .map(Entry::duplicate).collect();
        self.commit(self.next_id, next)
    }

    fn commit(&mut self, next_id: u64, entries: Vec<Entry>) -> Result<(), String> {
        self.commit_with(next_id, entries, || ())
    }

    fn commit_with(&mut self, next_id: u64, entries: Vec<Entry>, after_parent_creation: impl FnOnce()) -> Result<(), String> {
        self.commit_with_lock(next_id, entries, after_parent_creation, WriterLock::acquire)
    }

    fn commit_with_lock(&mut self, next_id: u64, entries: Vec<Entry>, after_parent_creation: impl FnOnce(),
        acquire_lock: impl FnOnce(&Path) -> Result<WriterLock, String>) -> Result<(), String> {
        let plaintext = encode_entries(next_id, &entries)?;
        #[cfg(test)]
        if self.path.is_none() {
            self.next_id = next_id;
            self.entries = entries;
            return Ok(());
        }
        let path = self.path.as_ref().ok_or("Choose a local profile before saving passwords.")?;
        let mut new_key = None;
        let mut new_wrapped = None;
        if self.key.is_none() {
            let (key, wrapped) = generate_key(crate::password_security::protect_key)?;
            new_wrapped = Some(wrapped);
            new_key = Some(key);
        }
        let key = new_key.as_ref().or(self.key.as_ref()).ok_or("Vault key is unavailable.")?;
        let wrapped = new_wrapped.as_deref().unwrap_or(&self.wrapped_key);
        let encoded = encode_file(&key.0, wrapped, &plaintext.0)?;
        let parent = path.parent().ok_or("The password vault has no parent folder.")?;
        let mut directories = fs::DirBuilder::new();
        directories.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            directories.mode(0o700);
        }
        directories.create(parent).map_err(|error| format!("Cannot create the password-vault folder: {error}"))?;
        #[cfg(windows)]
        self.check_selected_parent(path)?;
        after_parent_creation();
        #[cfg(windows)]
        self.check_selected_parent(path)?;
        let _lock = acquire_lock(path)?;
        #[cfg(windows)]
        ensure_vault_writer_parent(_lock.file.as_ref().unwrap(),
            self.selected_parent.as_deref().ok_or("The selected password-vault folder is unavailable.")?)?;
        self.check_original(path)?;
        #[cfg(windows)]
        self.check_selected_parent(path)?;
        let mut staged = Temporary::create(path)?;
        #[cfg(windows)]
        ensure_vault_writer_parent(staged.file.as_ref().unwrap(),
            self.selected_parent.as_deref().ok_or("The selected password-vault folder is unavailable.")?)?;
        let file = staged.file.as_mut().ok_or("The staged vault is unavailable.")?;
        file.write_all(&encoded).and_then(|()| file.sync_all())
            .map_err(|error| format!("Cannot finish saving the encrypted vault: {error}"))?;
        // Keep the Windows DELETE-capable handle through rename, so failed
        // cleanup targets only the staged file opened by this writer.
        #[cfg(not(windows))]
        staged.file.take();
        self.check_original(path)?;
        #[cfg(windows)]
        {
            self.check_selected_parent(path)?;
            let selected_parent = self.selected_parent.as_deref().ok_or("The selected password-vault folder is unavailable.")?;
            ensure_vault_writer_parent(_lock.file.as_ref().unwrap(), selected_parent)?;
            ensure_vault_writer_parent(staged.file.as_ref().unwrap(), selected_parent)?;
        }
        #[cfg(windows)]
        install_owned_stage(&mut staged, path)?;
        #[cfg(not(windows))]
        {
            fs::rename(&staged.path, path)
                .map_err(|error| format!("Cannot replace the encrypted vault: {error}"))?;
            staged.installed = true;
        }
        self.original = Some(encoded);
        if let Some(key) = new_key { self.key = Some(key); }
        if let Some(wrapped) = new_wrapped { self.wrapped_key = wrapped; }
        self.next_id = next_id;
        self.entries = entries;
        Ok(())
    }

    #[cfg(windows)]
    fn check_selected_parent(&self, path: &Path) -> Result<(), String> {
        use std::os::windows::fs::MetadataExt;
        let expected = self.selected_parent.as_ref().ok_or("The selected password-vault folder is unavailable.")?;
        let parent = path.parent().ok_or("The password vault has no parent folder.")?;
        let metadata = fs::symlink_metadata(parent)
            .map_err(|error| format!("Cannot inspect the password-vault folder: {error}"))?;
        if metadata.file_attributes() & 0x400 != 0 || !metadata.is_dir() {
            return Err("The password-vault folder was redirected before saving.".into());
        }
        let actual = fs::canonicalize(parent)
            .map_err(|error| format!("Cannot resolve the password-vault folder before saving: {error}"))?;
        if &actual != expected {
            return Err("The password-vault folder changed before saving.".into());
        }
        Ok(())
    }

    fn check_original(&self, path: &Path) -> Result<(), String> {
        self.ensure_current()?;
        if fs::metadata(path).is_ok_and(|metadata| metadata.permissions().readonly()) {
            return Err("The password vault is read-only. No saved passwords were changed.".into());
        }
        Ok(())
    }
}

fn generate_key(
    protect: impl FnOnce(&[u8; 32]) -> Result<Vec<u8>, String>,
) -> Result<(SecretKey, Vec<u8>), String> {
    let mut key = SecretKey([0; 32]);
    crate::random::fill(&mut key.0)?;
    let wrapped = protect(&key.0)?;
    if wrapped.is_empty() || wrapped.len() > MAX_WRAPPED_KEY {
        return Err("Windows returned an invalid protected vault key.".into());
    }
    Ok((key, wrapped))
}

/// Exact scheme/host/port scope. Insecure HTTP is allowed only for literal
/// loopback addresses and localhost; sibling hosts and subdomains never match.
pub fn canonical_origin(site: &str) -> Result<String, String> {
    let (url, _) = crate::url::parse(site)?;
    let loopback = url.host == "localhost"
        || url.host.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback());
    if !url.secure && !loopback {
        return Err("Save passwords for HTTPS sites, or HTTP on localhost only.".into());
    }
    Ok(format!("{}://{}", if url.secure { "https" } else { "http" }, url.host_header()))
}

#[cfg(windows)]
fn selected_vault_parent(parent: &Path) -> Result<PathBuf, String> {
    // Opening a fresh profile is side-effect free. Resolve the nearest existing
    // ancestor, then retain the missing suffix as the selected destination.
    for ancestor in parent.ancestors() {
        match fs::canonicalize(ancestor) {
            Ok(mut selected) => {
                let suffix = parent.strip_prefix(ancestor)
                    .map_err(|error| format!("Cannot locate the selected password-vault folder: {error}"))?;
                selected.push(suffix);
                return Ok(selected);
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(format!("Cannot resolve the selected password-vault folder: {error}")),
        }
    }
    Err("Cannot resolve the selected password-vault folder.".into())
}

pub fn vault_path(profile_path: &Path) -> Result<PathBuf, String> {
    let name = profile_path.file_name().ok_or("A local profile filename is required.")?;
    let mut filename = name.to_os_string();
    filename.push(".passwords.vault");
    let path = profile_path.with_file_name(filename);
    if path.is_absolute() {
        Ok(path)
    } else {
        std::env::current_dir().map(|directory| directory.join(path))
            .map_err(|error| format!("Cannot locate the local profile: {error}"))
    }
}

fn validate_credential(username: &str, password: &str) -> Result<(), String> {
    if username.contains('\0') || password.contains('\0') {
        return Err("Saved credentials cannot contain a null character.".into());
    }
    if password.is_empty() {
        return Err("Enter a password to save.".into());
    }
    Ok(())
}

fn encode_entries(next_id: u64, entries: &[Entry]) -> Result<SecretBytes, String> {
    let mut size = 12usize;
    for entry in entries {
        size = size.checked_add(20).and_then(|n| n.checked_add(entry.origin.len()))
            .and_then(|n| n.checked_add(entry.username.len()))
            .and_then(|n| n.checked_add(entry.password.0.len()))
            .ok_or("The password vault is too large.")?;
    }
    if size > MAX_PAYLOAD {
        return Err("The password vault exceeds the encryption format's supported size.".into());
    }
    let mut output = SecretBytes(Vec::new());
    output.0.try_reserve_exact(size).map_err(|_| "Cannot allocate the encrypted-vault input.")?;
    output.0.extend_from_slice(&next_id.to_le_bytes());
    output.0.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    for entry in entries {
        output.0.extend_from_slice(&entry.id.to_le_bytes());
        for bytes in [entry.origin.as_bytes(), entry.username.as_bytes(), &entry.password.0] {
            output.0.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
            output.0.extend_from_slice(bytes);
        }
    }
    Ok(output)
}

fn encode_file(key: &[u8; 32], wrapped: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, String> {
    if wrapped.is_empty() || wrapped.len() > MAX_WRAPPED_KEY {
        return Err("The protected vault key has an invalid length.".into());
    }
    let mut nonce = [0; 12];
    crate::random::fill(&mut nonce)?;
    let mut output = Vec::with_capacity(FIXED_HEADER + wrapped.len());
    output.extend_from_slice(MAGIC);
    output.extend_from_slice(&VERSION.to_le_bytes());
    output.extend_from_slice(&(wrapped.len() as u32).to_le_bytes());
    output.extend_from_slice(&nonce);
    output.extend_from_slice(wrapped);
    let ciphertext = crate::crypto_aes_gcm::seal(key, &nonce, &output, plaintext)?;
    output.extend_from_slice(&ciphertext);
    Ok(output)
}

struct Loaded {
    key: SecretKey,
    wrapped_key: Vec<u8>,
    next_id: u64,
    entries: Vec<Entry>,
}

fn decode_file(
    bytes: &[u8],
    unprotect: impl FnOnce(&[u8]) -> Result<[u8; 32], String>,
) -> Result<Loaded, String> {
    if bytes.len() > MAX_FILE || !bytes.starts_with(MAGIC) {
        return Err("The password vault has an invalid format. Its contents have not been changed.".into());
    }
    let mut reader = Reader { bytes, position: MAGIC.len() };
    if reader.u32()? != VERSION {
        return Err("This password-vault version is not supported. Its contents have not been changed.".into());
    }
    let wrapped_len = reader.u32()? as usize;
    if wrapped_len == 0 || wrapped_len > MAX_WRAPPED_KEY {
        return Err("The password vault has an invalid protected-key length.".into());
    }
    let nonce: [u8; 12] = reader.take(12)?.try_into().map_err(|_| "Invalid vault nonce.")?;
    let wrapped = reader.take(wrapped_len)?;
    let header_end = reader.position;
    let key = SecretKey(unprotect(wrapped)?);
    let plaintext = SecretBytes(crate::crypto_aes_gcm::open(
        &key.0, &nonce, &bytes[..header_end], &bytes[header_end..],
    ).map_err(|_| "The password vault could not be authenticated. Its contents have not been changed.")?);
    let (next_id, entries) = decode_entries(&plaintext.0)?;
    Ok(Loaded { key, wrapped_key: wrapped.to_vec(), next_id, entries })
}

fn decode_entries(bytes: &[u8]) -> Result<(u64, Vec<Entry>), String> {
    let mut reader = Reader { bytes, position: 0 };
    let next_id = reader.u64()?;
    let count = reader.u32()? as usize;
    if next_id == 0 || count > (bytes.len() - reader.position) / 20 {
        return Err("The password vault has an invalid record count or identity.".into());
    }
    let mut entries = Vec::new();
    entries.try_reserve_exact(count).map_err(|_| "Cannot allocate saved-password records.")?;
    let mut ids = HashSet::new();
    let mut accounts = HashSet::new();
    for _ in 0..count {
        let id = reader.u64()?;
        let origin = reader.text()?.to_owned();
        let username = reader.text()?.to_owned();
        let password = reader.text()?;
        validate_credential(&username, password)?;
        if id == 0 || id >= next_id || !ids.insert(id)
            || canonical_origin(&origin)? != origin
            || !accounts.insert((origin.clone(), username.clone()))
        {
            return Err("The password vault has an invalid or duplicate credential record.".into());
        }
        entries.push(Entry { id, origin, username, password: SecretBytes(password.as_bytes().to_vec()) });
    }
    if reader.position != bytes.len() {
        return Err("The password vault contains unexpected trailing data.".into());
    }
    Ok((next_id, entries))
}

struct Reader<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8], String> {
        let end = self.position.checked_add(count).ok_or("Invalid password-vault length.")?;
        let result = self.bytes.get(self.position..end).ok_or("The password vault is truncated.")?;
        self.position = end;
        Ok(result)
    }

    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().map_err(|_| "Invalid vault length.")?))
    }

    fn u64(&mut self) -> Result<u64, String> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().map_err(|_| "Invalid vault identity.")?))
    }

    fn text(&mut self) -> Result<&'a str, String> {
        let length = self.u32()? as usize;
        std::str::from_utf8(self.take(length)?).map_err(|_| "The password vault contains invalid text.".into())
    }
}

fn read_snapshot(path: &Path) -> Result<Option<Vec<u8>>, String> {
    read_snapshot_with(path, || {})
}

// The no-op production callback lets tests inject a deterministic change at
// the existing pathname-check/open boundary without a timing-dependent race.
fn read_snapshot_with(path: &Path, after_check: impl FnOnce()) -> Result<Option<Vec<u8>>, String> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("Cannot inspect the password vault: {error}")),
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return Err("The password vault cannot be a reparse point.".into());
        }
    }
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err("The password vault must be a regular file.".into());
    }
    if metadata.len() > MAX_FILE as u64 {
        return Err("The password vault exceeds the supported encrypted-file size.".into());
    }
    #[cfg(windows)]
    let expected = fs::canonicalize(path)
        .map_err(|error| format!("Cannot resolve the password vault: {error}"))?;
    after_check();
    #[cfg(windows)]
    let file = {
        use std::os::windows::fs::OpenOptionsExt;
        let mut options = OpenOptions::new();
        options.read(true).custom_flags(0x0020_0000); // FILE_FLAG_OPEN_REPARSE_POINT
        options.open(path)
    };
    #[cfg(not(windows))]
    let file = File::open(path);
    let file = file.map_err(|error| format!("Cannot open the password vault: {error}"))?;
    let opened = file.metadata()
        .map_err(|error| format!("Cannot inspect the opened vault: {error}"))?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if opened.file_attributes() & 0x400 != 0 {
            return Err("The opened password vault is a reparse point.".into());
        }
    }
    if opened.file_type().is_symlink() || !opened.is_file() {
        return Err("The opened password vault is not a regular file.".into());
    }
    if opened.len() > MAX_FILE as u64 {
        return Err("The password vault exceeds the supported encrypted-file size.".into());
    }
    #[cfg(windows)]
    ensure_vault_identity(&file, &expected)?;
    let mut bytes = Vec::new();
    file.take(MAX_FILE as u64 + 1).read_to_end(&mut bytes)
        .map_err(|error| format!("Cannot read the password vault: {error}"))?;
    if bytes.len() > MAX_FILE {
        return Err("The password vault exceeds the supported encrypted-file size.".into());
    }
    Ok(Some(bytes))
}

#[cfg(windows)]
fn ensure_vault_identity(file: &File, expected: &Path) -> Result<(), String> {
    if opened_vault_path(file)? != expected {
        return Err("The opened password vault path changed before loading.".into());
    }
    Ok(())
}

#[cfg(windows)]
fn ensure_vault_writer_parent(file: &File, selected_parent: &Path) -> Result<(), String> {
    if opened_vault_path(file)?.parent() != Some(selected_parent) {
        return Err("The opened password-vault writer parent changed before saving.".into());
    }
    Ok(())
}

#[cfg(windows)]
fn opened_vault_path(file: &File) -> Result<PathBuf, String> {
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
        let length = unsafe {
            GetFinalPathNameByHandleW(file.as_raw_handle(), path.as_mut_ptr(), path.len() as u32, 0)
        } as usize;
        if length == 0 {
            return Err(format!("Cannot resolve the opened password vault: {}", std::io::Error::last_os_error()));
        }
        if length < path.len() {
            return Ok(PathBuf::from(OsString::from_wide(&path[..length])));
        }
        if length > 32768 {
            return Err("The opened password vault path is too long.".into());
        }
        path.resize(length + 1, 0);
    }
}

fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.file_name().expect("validated vault filename").to_os_string();
    name.push(suffix);
    path.with_file_name(name)
}

fn create_private_file(path: &Path) -> std::io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

#[cfg(windows)]
fn create_owned_stage_file(path: &Path) -> std::io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    OpenOptions::new().write(true).create_new(true)
        .access_mode(0x4001_0000) // GENERIC_WRITE | DELETE
        .share_mode(0x5) // FILE_SHARE_READ | FILE_SHARE_DELETE
        .open(path)
}

#[cfg(windows)]
fn remove_owned_stage_file(file: &File) -> std::io::Result<()> {
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle;
    #[link(name = "kernel32")]
    extern "system" {
        fn SetFileInformationByHandle(
            file: *mut c_void, class: i32, information: *const c_void, length: u32,
        ) -> i32;
    }
    let delete_file: i32 = 1; // FILE_DISPOSITION_INFO.DeleteFile
    let done = unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(), 4, // FileDispositionInfo
            (&delete_file as *const i32).cast(), std::mem::size_of_val(&delete_file) as u32,
        )
    };
    if done == 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) }
}

#[cfg(windows)]
fn install_owned_stage(staged: &mut Temporary, destination: &Path) -> Result<(), String> {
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
    let file = staged.file.as_ref().ok_or("The opened vault stage is unavailable.")?;
    let name: Vec<u16> = destination.as_os_str().encode_wide().chain(Some(0)).collect();
    let name_bytes = (name.len() - 1) * std::mem::size_of::<u16>();
    let offset = std::mem::offset_of!(FileRenameInfo, file_name);
    let buffer_bytes = offset + name.len() * std::mem::size_of::<u16>();
    let mut buffer = vec![0u64; buffer_bytes.div_ceil(std::mem::size_of::<u64>())];
    let info = buffer.as_mut_ptr().cast::<FileRenameInfo>();
    unsafe {
        (*info).replace_if_exists = 1;
        (*info).root_directory = std::ptr::null_mut();
        (*info).file_name_length = name_bytes as u32;
        std::ptr::copy_nonoverlapping(
            name.as_ptr(),
            std::ptr::addr_of_mut!((*info).file_name).cast::<u16>(),
            name.len(),
        );
    }
    // Move the browser-owned opened ciphertext, even if a different file now
    // occupies its former stage pathname. Never install that other file.
    let moved = unsafe {
        SetFileInformationByHandle(file.as_raw_handle(), 3, info.cast(), buffer_bytes as u32)
    };
    if moved == 0 {
        return Err(format!("Cannot replace the encrypted vault: {}", std::io::Error::last_os_error()));
    }
    staged.installed = true;
    Ok(())
}

struct WriterLock {
    path: PathBuf,
    file: Option<File>,
}

impl WriterLock {
    fn acquire(path: &Path) -> Result<Self, String> {
        let path = sibling(path, ".lock");
        #[cfg(windows)]
        let file = crate::profile::abandoned_save_files::create_lock(&path, |path| {
            use std::os::windows::fs::OpenOptionsExt;
            // The lock pathname belongs to this handle for its entire lifetime.
            // Deny another opener and let Windows delete this exact file on close.
            OpenOptions::new().write(true).create_new(true)
                .access_mode(0x4000_0000 | 0x0001_0000) // GENERIC_WRITE | DELETE
                .share_mode(0)
                .custom_flags(0x0400_0000) // FILE_FLAG_DELETE_ON_CLOSE
                .open(path)
        });
        #[cfg(not(windows))]
        let file = crate::profile::abandoned_save_files::create_lock(&path, create_private_file);
        let file = file.map_err(|error| format!("Cannot lock the password vault. Another window may be saving: {error}"))?;
        Ok(Self { path, file: Some(file) })
    }
}

impl Drop for WriterLock {
    fn drop(&mut self) {
        self.file.take();
        #[cfg(not(windows))]
        let _ = fs::remove_file(&self.path);
    }
}

struct Temporary {
    path: PathBuf,
    file: Option<File>,
    installed: bool,
}

impl Temporary {
    fn create(vault: &Path) -> Result<Self, String> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let suffix = format!(".tmp-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        let path = sibling(vault, &suffix);
        #[cfg(windows)]
        let file = create_owned_stage_file(&path);
        #[cfg(not(windows))]
        let file = create_private_file(&path);
        let file = file.map_err(|error| format!("Cannot stage the encrypted password vault: {error}"))?;
        Ok(Self { path, file: Some(file), installed: false })
    }
}

impl Drop for Temporary {
    fn drop(&mut self) {
        #[cfg(windows)]
        if let Some(file) = self.file.take() {
            if !self.installed {
                // Another occupant of the old stage pathname is unrelated.
                let _ = remove_owned_stage_file(&file);
            }
        }
        #[cfg(not(windows))]
        {
            self.file.take();
            if !self.installed { let _ = fs::remove_file(&self.path); }
        }
    }
}

#[cfg(test)]
mod secret_allocation_tests {
    use super::*;

    #[test]
    fn erase_clears_owned_spare_capacity() {
        let mut bytes = Vec::with_capacity(32);
        bytes.extend_from_slice(b"visible");
        for slot in bytes.spare_capacity_mut() {
            slot.write(0x5a);
        }
        erase_vec(&mut bytes);
        assert!(bytes.iter().all(|byte| *byte == 0));
        assert!(bytes.spare_capacity_mut().iter().all(|slot| unsafe { *slot.assume_init_ref() == 0 }));
    }
}

#[cfg(test)]
#[path = "password_store_tests.rs"]
mod tests;
