//! Dynamic HTTP Strict Transport Security policy primitives.
//! This module never accepts policy from page markup or an insecure response.
use crate::url::HttpUrl;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const NANOS_PER_SECOND: u32 = 1_000_000_000;
const MAX_POLICIES: usize = 4096;
const MAX_STORE_BYTES: usize = 2 * 1024 * 1024;
const STORE_HEADER: &str = "ChezCat HSTS 1";

// A field is bounded by the HTTP parser, but its finite decimal max-age can
// exceed every native integer. Keep exact seconds instead of capping to u64.
fn decimal_cmp(a: &str, b: &str) -> Ordering {
    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}

fn decimal_add_u64(a: &str, b: u64) -> String {
    let rhs = b.to_string();
    let mut left = a.bytes().rev();
    let mut right = rhs.bytes().rev();
    let mut carry = 0u8;
    let mut out = Vec::new();
    loop {
        let l = left.next();
        let r = right.next();
        if l.is_none() && r.is_none() && carry == 0 { break; }
        let sum = l.map_or(0, |v| v - b'0') + r.map_or(0, |v| v - b'0') + carry;
        out.push(b'0' + sum % 10);
        carry = sum / 10;
    }
    out.reverse();
    String::from_utf8(out).expect("decimal digits")
}

fn decimal_sub_u64(a: &str, b: u64) -> Option<String> {
    let rhs = b.to_string();
    if decimal_cmp(a, &rhs) == Ordering::Less { return None; }
    let mut right = rhs.bytes().rev();
    let mut borrow = 0i16;
    let mut out = Vec::with_capacity(a.len());
    for left in a.bytes().rev() {
        let digit = left as i16 - b'0' as i16 - borrow
            - right.next().map_or(0, |v| (v - b'0') as i16);
        if digit < 0 {
            out.push(b'0' + (digit + 10) as u8);
            borrow = 1;
        } else {
            out.push(b'0' + digit as u8);
            borrow = 0;
        }
    }
    while out.len() > 1 && out.last() == Some(&b'0') { out.pop(); }
    out.reverse();
    Some(String::from_utf8(out).expect("decimal digits"))
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Lifetime {
    seconds: String,
    nanos: u32,
}

impl Lifetime {
    fn zero() -> Self { Self { seconds: "0".into(), nanos: 0 } }
    fn is_zero(&self) -> bool { self.seconds == "0" && self.nanos == 0 }
    fn min(self, other: Self) -> Self {
        match decimal_cmp(&self.seconds, &other.seconds) {
            Ordering::Less => self,
            Ordering::Greater => other,
            Ordering::Equal => if self.nanos <= other.nanos { self } else { other },
        }
    }
    fn subtract(&self, elapsed: Duration) -> Self {
        let borrow = u64::from(elapsed.subsec_nanos() > self.nanos);
        let Some(seconds_to_subtract) = elapsed.as_secs().checked_add(borrow) else {
            return Self::zero();
        };
        let Some(seconds) = decimal_sub_u64(&self.seconds, seconds_to_subtract) else {
            return Self::zero();
        };
        let nanos = if borrow == 0 { self.nanos - elapsed.subsec_nanos() }
            else { NANOS_PER_SECOND + self.nanos - elapsed.subsec_nanos() };
        Self { seconds, nanos }
    }
}

struct Entry {
    deadline_seconds: String,
    deadline_nanos: u32,
    remaining: Lifetime,
    epoch: Instant,
    include_subdomains: bool,
}

impl Entry {
    fn remaining(&self, wall: Duration, steady: Instant) -> Result<Lifetime, String> {
        let elapsed = steady.checked_duration_since(self.epoch)
            .ok_or("The HSTS steady clock moved backward.")?;
        let wall_remaining = Lifetime {
            seconds: self.deadline_seconds.clone(),
            nanos: self.deadline_nanos,
        }.subtract(wall);
        Ok(self.remaining.subtract(elapsed).min(wall_remaining))
    }
}

fn wall_time(wall: SystemTime) -> Result<Duration, String> {
    wall.duration_since(UNIX_EPOCH)
        .map_err(|_| "The HSTS wall clock is before its supported epoch.".into())
}

/// The native owner supplies a distinct instance for each regular profile or
/// ephemeral private session. Policy is never keyed by scheme, port or page.
pub(crate) struct Store {
    entries: Mutex<BTreeMap<String, Entry>>,
    durable: Option<Mutex<Durable>>,
    failure: Mutex<Option<String>>,
    clear_epoch: AtomicU64,
}

struct Durable {
    path: PathBuf,
    original: Option<Vec<u8>>,
    generation: u64,
}

impl Store {
    pub(crate) fn memory() -> Self {
        Self {
            entries: Mutex::new(BTreeMap::new()),
            durable: None,
            failure: Mutex::new(None),
            clear_epoch: AtomicU64::new(0),
        }
    }

    pub(crate) fn open(path: PathBuf) -> Result<Self, String> {
        if !path.is_absolute() || path.file_name().is_none() {
            return Err("The HSTS store path must name an absolute file.".into());
        }
        crate::profile::abandoned_save_files::remove_sibling_stages(&path);
        let original = read_snapshot(&path)?;
        let (generation, clear_epoch, entries) = match &original {
            Some(bytes) => decode_store(bytes, wall_time(SystemTime::now())?, Instant::now())?,
            None => (0, 0, BTreeMap::new()),
        };
        let store = Self {
            entries: Mutex::new(entries),
            durable: Some(Mutex::new(Durable { path, original, generation })),
            failure: Mutex::new(None),
            clear_epoch: AtomicU64::new(clear_epoch),
        };
        // This commits the reduced wall-clock upper bound before HTTP is
        // admitted. An interrupted or denied checkpoint refuses insecure use.
        if store.durable.as_ref().is_some_and(|durable| durable.lock().is_ok_and(|d| d.original.is_some())) {
            let entries = store.entries.lock().map_err(|_| "The HSTS policy lock is unavailable.")?;
            store.persist(&entries, wall_time(SystemTime::now())?, Instant::now())?;
        }
        Ok(store)
    }

    /// An unreadable, corrupt or future-version store is not an empty store.
    /// Secure requests may continue; uncertain HTTP transport is refused.
    pub(crate) fn unavailable(reason: String) -> Self {
        Self { failure: Mutex::new(Some(reason)), ..Self::memory() }
    }

    fn ensure_usable(&self) -> Result<(), String> {
        if self.failure.lock().map_err(|_| "The HSTS failure state is unavailable.")?.is_some() {
            return Err("The transport-security store cannot be evaluated; insecure transport is blocked.".into());
        }
        if let Some(durable) = &self.durable {
            let durable = durable.lock().map_err(|_| "The HSTS store lock is unavailable.")?;
            if read_snapshot(&durable.path)? != durable.original {
                return Err("The transport-security store changed outside this browser; insecure transport is blocked until it is reopened.".into());
            }
        }
        Ok(())
    }

    fn persist(&self, entries: &BTreeMap<String, Entry>, wall: Duration, steady: Instant) -> Result<(), String> {
        let Some(durable) = &self.durable else { return Ok(()); };
        let mut durable = durable.lock().map_err(|_| "The HSTS store lock is unavailable.")?;
        let result = commit_store(&mut durable, entries,
            self.clear_epoch.load(AtomicOrdering::Acquire), wall, steady);
        if let Err(error) = &result {
            *self.failure.lock().map_err(|_| "The HSTS failure state is unavailable.")? = Some(error.clone());
        }
        result
    }

    /// Observe only after the HTTP exchange has authenticated TLS without an
    /// underlying warning. The first STS field governs if duplicates arrive.
    pub(crate) fn observe(
        &self, url: &HttpUrl, fields: &[(String, String)], wall: SystemTime, steady: Instant,
    ) -> Result<bool, String> {
        self.observe_at_generation(url, fields, wall, steady, self.clear_generation())
    }

    pub(crate) fn clear_generation(&self) -> u64 {
        self.clear_epoch.load(AtomicOrdering::Acquire)
    }

    pub(crate) fn observe_at_generation(
        &self, url: &HttpUrl, fields: &[(String, String)], wall: SystemTime,
        steady: Instant, expected_clear_generation: u64,
    ) -> Result<bool, String> {
        if !url.secure { return Ok(false); }
        let Some(host) = domain(&url.host) else { return Ok(false); };
        let Some((_, value)) = fields.iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("strict-transport-security"))
        else { return Ok(false); };
        let Some(directive) = parse_field(value) else { return Ok(false); };
        self.ensure_usable()?;
        let now = wall_time(wall)?;
        let mut entries = self.entries.lock().map_err(|_| "The HSTS policy lock is unavailable.")?;
        if self.clear_generation() != expected_clear_generation { return Ok(false); }
        let mut expired = Vec::new();
        for (key, entry) in entries.iter() {
            if entry.remaining(now, steady)?.is_zero() { expired.push(key.clone()); }
        }
        for key in expired { entries.remove(&key); }
        if directive.max_age == "0" {
            let changed = entries.remove(&host).is_some();
            if changed { self.persist(&entries, now, steady)?; }
            return Ok(changed);
        }
        if !entries.contains_key(&host) && entries.len() >= MAX_POLICIES {
            return Err("The HSTS policy capacity is exhausted.".into());
        }
        entries.insert(host, Entry {
            deadline_seconds: decimal_add_u64(&directive.max_age, now.as_secs()),
            deadline_nanos: now.subsec_nanos(),
            remaining: Lifetime { seconds: directive.max_age, nanos: 0 },
            epoch: steady,
            include_subdomains: directive.include_subdomains,
        });
        self.persist(&entries, now, steady)?;
        Ok(true)
    }

    /// Browser-owned clearing is generation ordered. A response that started
    /// before this action cannot restore a policy after acknowledged clear.
    pub(crate) fn clear_all(&self, wall: SystemTime, steady: Instant) -> Result<(), String> {
        self.ensure_usable()?;
        let mut entries = self.entries.lock().map_err(|_| "The HSTS policy lock is unavailable.")?;
        let next = self.clear_generation().checked_add(1)
            .ok_or("The HSTS clear generation is exhausted.")?;
        entries.clear();
        self.clear_epoch.store(next, AtomicOrdering::Release);
        self.persist(&entries, wall_time(wall)?, steady)
    }

    /// Rewrite the actual transport URI before request guards, DNS and TLS.
    /// A clock or store failure refuses insecure transport instead of treating
    /// uncertain prior policy as absence.
    pub(crate) fn transport_url(
        &self, url: &HttpUrl, wall: SystemTime, steady: Instant,
    ) -> Result<HttpUrl, String> {
        if url.secure { return Ok(url.clone()); }
        self.ensure_usable()?;
        let Some(host) = domain(&url.host) else { return Ok(url.clone()); };
        let now = wall_time(wall)?;
        let mut entries = self.entries.lock().map_err(|_| "The HSTS policy lock is unavailable.")?;
        let mut matches = false;
        let mut expired = Vec::new();
        for (policy_host, entry) in entries.iter() {
            let remaining = entry.remaining(now, steady)?;
            if remaining.is_zero() {
                expired.push(policy_host.clone());
            } else if governs(policy_host, entry.include_subdomains, &host) {
                matches = true;
            }
        }
        let changed = !expired.is_empty();
        for host in expired { entries.remove(&host); }
        if changed { self.persist(&entries, now, steady)?; }
        Ok(if matches { upgrade(url) } else { url.clone() })
    }
}

/// An accepted STS field. Unknown, syntactically valid directives are ignored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Directive {
    pub max_age: String,
    pub include_subdomains: bool,
}

fn token(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
        || matches!(byte, b'!' | b'#' | b'$' | b'%' | b'&' | b'\'' | b'*'
            | b'+' | b'-' | b'.' | b'^' | b'_' | b'\x60' | b'|' | b'~')
}

fn trim_lws(mut value: &[u8]) -> &[u8] {
    while value.first().is_some_and(|b| *b == b' ' || *b == b'\t') {
        value = &value[1..];
    }
    while value.last().is_some_and(|b| *b == b' ' || *b == b'\t') {
        value = &value[..value.len() - 1];
    }
    value
}

fn directive_value(value: &[u8]) -> Option<Vec<u8>> {
    if value.first() != Some(&b'"') {
        return value.iter().all(|b| token(*b)).then(|| value.to_vec());
    }
    if value.len() < 2 || value.last() != Some(&b'"') {
        return None;
    }
    let mut decoded = Vec::new();
    let mut index = 1;
    while index < value.len() - 1 {
        let byte = value[index];
        if byte == b'\\' {
            index += 1;
            let escaped = *value.get(index)?;
            if (escaped < b' ' && escaped != b'\t') || escaped == 0x7f {
                return None;
            }
            decoded.push(escaped);
        } else if byte == b'"' || (byte < b' ' && byte != b'\t') || byte == 0x7f {
            return None;
        } else {
            decoded.push(byte);
        }
        index += 1;
    }
    Some(decoded)
}

/// Parse one complete field. Duplicate directives and malformed unknown
/// directives invalidate the whole field rather than selecting a convenient
/// subset. HTTP's response parser already bounds each field to 8 KiB.
pub(super) fn parse_field(field: &str) -> Option<Directive> {
    let mut max_age = None;
    let mut include_subdomains = false;
    let mut seen = std::collections::HashSet::new();
    let mut parts = Vec::new();
    let mut start = 0;
    let mut quoted = false;
    let mut escaped = false;
    for (index, byte) in field.bytes().enumerate() {
        if escaped {
            escaped = false;
        } else if quoted && byte == b'\\' {
            escaped = true;
        } else if byte == b'"' {
            quoted = !quoted;
        } else if byte == b';' && !quoted {
            parts.push(&field.as_bytes()[start..index]);
            start = index + 1;
        }
    }
    if quoted || escaped {
        return None;
    }
    parts.push(&field.as_bytes()[start..]);
    for raw in parts {
        let raw = trim_lws(raw);
        if raw.is_empty() {
            return None;
        }
        let (name, value) = match raw.iter().position(|b| *b == b'=') {
            Some(at) => (trim_lws(&raw[..at]), Some(trim_lws(&raw[at + 1..]))),
            None => (raw, None),
        };
        if name.is_empty() || !name.iter().all(|b| token(*b)) {
            return None;
        }
        let lower = name.iter().map(u8::to_ascii_lowercase).collect::<Vec<_>>();
        if !seen.insert(lower.clone()) {
            return None;
        }
        let decoded = match value {
            Some(value) => Some(directive_value(value)?),
            None => None,
        };
        match lower.as_slice() {
            b"max-age" => {
                let digits = decoded?;
                if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
                    return None;
                }
                let first_nonzero = digits.iter().position(|digit| *digit != b'0')
                    .unwrap_or(digits.len() - 1);
                max_age = Some(String::from_utf8(digits[first_nonzero..].to_vec()).ok()?);
            }
            b"includesubdomains" => {
                if decoded.is_some() {
                    return None;
                }
                include_subdomains = true;
            }
            _ => {}
        }
    }
    Some(Directive { max_age: max_age?, include_subdomains })
}

/// The existing URL parser supplies ASCII canonical host syntax. HSTS alone
/// treats one terminal root dot as equivalent; IP literals never enter policy.
pub(super) fn domain(host: &str) -> Option<String> {
    let host = host.strip_suffix('.').unwrap_or(host);
    if host.is_empty() || host.ends_with('.') || host.parse::<IpAddr>().is_ok() {
        return None;
    }
    if !host.is_ascii() || host.split('.').any(|label| label.is_empty()
        || !label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')) {
        return None;
    }
    Some(host.to_ascii_lowercase())
}

pub(super) fn governs(policy_host: &str, include_subdomains: bool, target: &str) -> bool {
    target.eq_ignore_ascii_case(policy_host)
        || include_subdomains
            && target.len() > policy_host.len()
            && target.as_bytes()[target.len() - policy_host.len() - 1] == b'.'
            && target[target.len() - policy_host.len()..].eq_ignore_ascii_case(policy_host)
}

/// Only the URI used for transport changes. The caller retains its authored
/// URL and fragment; an explicit port 80 becomes 443, other ports survive.
pub(super) fn upgrade(url: &HttpUrl) -> HttpUrl {
    let mut next = url.clone();
    if !next.secure {
        next.secure = true;
        if next.port == 80 {
            next.port = 443;
        }
    }
    next
}

fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.file_name().expect("validated HSTS file name").to_os_string();
    name.push(suffix);
    path.with_file_name(name)
}

fn read_snapshot(path: &Path) -> Result<Option<Vec<u8>>, String> {
    read_snapshot_after_check(path, || {})
}

fn read_snapshot_after_check(path: &Path, after_check: impl FnOnce()) -> Result<Option<Vec<u8>>, String> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("Cannot inspect the transport-security store: {error}")),
    };
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err("The transport-security store must be an ordinary file.".into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return Err("A reparse-point transport-security store is not accepted.".into());
        }
    }
    if metadata.len() > MAX_STORE_BYTES as u64 {
        return Err("The transport-security store exceeds 2 MiB.".into());
    }
    #[cfg(windows)]
    let selected_path = fs::canonicalize(path)
        .map_err(|error| format!("Cannot resolve selected transport-security store: {error}"))?;
    after_check();
    #[cfg(windows)]
    let file = {
        use std::os::windows::fs::OpenOptionsExt;
        OpenOptions::new().read(true).custom_flags(0x0020_0000).open(path)
    };
    #[cfg(not(windows))]
    let file = File::open(path);
    let file = file.map_err(|error| format!("Cannot open the transport-security store: {error}"))?;
    let opened = file.metadata().map_err(|error| format!("Cannot inspect the opened transport-security store: {error}"))?;
    if !opened.is_file() {
        return Err("The opened transport-security store is not an ordinary file.".into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if opened.file_attributes() & 0x400 != 0 {
            return Err("The opened transport-security store is a reparse point.".into());
        }
    }
    #[cfg(windows)]
    ensure_hsts_identity(&file, &selected_path)?;
    let mut bytes = Vec::new();
    file.take(MAX_STORE_BYTES as u64 + 1).read_to_end(&mut bytes)
        .map_err(|error| format!("Cannot read the transport-security store: {error}"))?;
    if bytes.len() > MAX_STORE_BYTES {
        return Err("The transport-security store exceeds 2 MiB.".into());
    }
    Ok(Some(bytes))
}

#[cfg(windows)]
fn ensure_hsts_identity(file: &File, selected: &Path) -> Result<(), String> {
    if opened_hsts_path(file)? != selected {
        return Err("The opened transport-security store path changed before loading.".into());
    }
    Ok(())
}

#[cfg(windows)]
fn ensure_hsts_writer_parent(file: &File, selected_parent: &Path) -> Result<(), String> {
    if opened_hsts_path(file)?.parent() != Some(selected_parent) {
        return Err("The opened HSTS writer parent changed before committing.".into());
    }
    Ok(())
}

#[cfg(windows)]
fn opened_hsts_path(file: &File) -> Result<PathBuf, String> {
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
        // FILE_NAME_NORMALIZED | VOLUME_NAME_DOS matches fs::canonicalize.
        let length = unsafe {
            GetFinalPathNameByHandleW(file.as_raw_handle(), path.as_mut_ptr(), path.len() as u32, 0)
        } as usize;
        if length == 0 {
            return Err(format!(
                "Cannot resolve opened transport-security store: {}",
                std::io::Error::last_os_error()
            ));
        }
        if length < path.len() {
            return Ok(PathBuf::from(OsString::from_wide(&path[..length])));
        }
        if length > 32768 {
            return Err("The opened transport-security store path is too long.".into());
        }
        path.resize(length + 1, 0);
    }
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        text.push(DIGITS[(byte >> 4) as usize] as char);
        text.push(DIGITS[(byte & 15) as usize] as char);
    }
    text
}

fn decimal(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit())
        && (value.len() == 1 || !value.starts_with('0'))
}

fn decode_store(bytes: &[u8], wall: Duration, steady: Instant) -> Result<(u64, u64, BTreeMap<String, Entry>), String> {
    if bytes.len() > MAX_STORE_BYTES || !bytes.ends_with(b"\n") {
        return Err("The transport-security store is incomplete or oversized.".into());
    }
    let checksum_start = bytes[..bytes.len() - 1].iter().rposition(|byte| *byte == b'\n')
        .map(|index| index + 1).ok_or("The transport-security store has no checksum line.")?;
    let checksum = std::str::from_utf8(&bytes[checksum_start..bytes.len() - 1])
        .map_err(|_| "The transport-security store checksum is invalid.")?
        .strip_prefix("sha256\t").ok_or("The transport-security store has no checksum.")?;
    if checksum != hex(&crate::crypto_hash::sha256(&bytes[..checksum_start])) {
        return Err("The transport-security store integrity check failed.".into());
    }
    let text = std::str::from_utf8(&bytes[..checksum_start])
        .map_err(|_| "The transport-security store is not UTF-8.")?;
    let mut lines = text.lines();
    if lines.next() != Some(STORE_HEADER) {
        return Err("The transport-security store version is not supported.".into());
    }
    let generation = lines.next().and_then(|line| line.strip_prefix("generation\t"))
        .filter(|value| decimal(value))
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|value| *value != 0)
        .ok_or("The transport-security generation is invalid.")?;
    let clear_epoch = lines.next().and_then(|line| line.strip_prefix("clear_epoch\t"))
        .filter(|value| decimal(value))
        .and_then(|value| value.parse::<u64>().ok())
        .ok_or("The transport-security clear generation is invalid.")?;
    let mut entries = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for line in lines {
        let fields = line.split('\t').collect::<Vec<_>>();
        let ["record", host, deadline_seconds, deadline_nanos, remaining_seconds, remaining_nanos, include] = fields.as_slice() else {
            return Err("The transport-security store contains an invalid record.".into());
        };
        if !seen.insert(*host) || seen.len() > MAX_POLICIES
            || domain(host).as_deref() != Some(*host)
            || !decimal(deadline_seconds) || !decimal(remaining_seconds)
            || !decimal(deadline_nanos) || !decimal(remaining_nanos) {
            return Err("The transport-security store contains an invalid key or lifetime.".into());
        }
        let deadline_nanos = deadline_nanos.parse::<u32>().map_err(|_| "Invalid HSTS deadline fraction.")?;
        let remaining_nanos = remaining_nanos.parse::<u32>().map_err(|_| "Invalid HSTS remaining fraction.")?;
        if deadline_nanos >= NANOS_PER_SECOND || remaining_nanos >= NANOS_PER_SECOND {
            return Err("The transport-security store contains an out-of-range fraction.".into());
        }
        let include_subdomains = match *include {
            "0" => false,
            "1" => true,
            _ => return Err("The transport-security store contains an invalid subdomain flag.".into()),
        };
        let entry = Entry {
            deadline_seconds: (*deadline_seconds).into(),
            deadline_nanos,
            remaining: Lifetime { seconds: (*remaining_seconds).into(), nanos: remaining_nanos },
            epoch: steady,
            include_subdomains,
        };
        let remaining = entry.remaining(wall, steady)?;
        if !remaining.is_zero() {
            entries.insert((*host).into(), Entry { remaining, ..entry });
        }
    }
    Ok((generation, clear_epoch, entries))
}

fn encode_store(entries: &BTreeMap<String, Entry>, generation: u64, clear_epoch: u64,
    wall: Duration, steady: Instant) -> Result<Vec<u8>, String> {
    let mut text = format!("{STORE_HEADER}\ngeneration\t{generation}\nclear_epoch\t{clear_epoch}\n");
    for (host, entry) in entries {
        let remaining = entry.remaining(wall, steady)?;
        if remaining.is_zero() { continue; }
        use std::fmt::Write as _;
        writeln!(text, "record\t{host}\t{}\t{}\t{}\t{}\t{}",
            entry.deadline_seconds, entry.deadline_nanos, remaining.seconds, remaining.nanos,
            u8::from(entry.include_subdomains))
            .map_err(|_| "Cannot encode transport-security state.")?;
        if text.len() > MAX_STORE_BYTES - 72 {
            return Err("The transport-security store exceeds 2 MiB.".into());
        }
    }
    let checksum = hex(&crate::crypto_hash::sha256(text.as_bytes()));
    text.push_str(&format!("sha256\t{checksum}\n"));
    Ok(text.into_bytes())
}

#[cfg(windows)]
fn create_owned_sidecar_file(path: &Path) -> std::io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    OpenOptions::new().write(true).create_new(true)
        .access_mode(0x4001_0000) // GENERIC_WRITE | DELETE
        .share_mode(0x5) // FILE_SHARE_READ | FILE_SHARE_DELETE
        .open(path)
}

#[cfg(windows)]
fn remove_owned_sidecar_file(file: &File) -> std::io::Result<()> {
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
fn install_owned_stage(temporary: &mut OwnedPath, destination: &Path) -> Result<(), String> {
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
    let file = temporary.file.as_ref().ok_or("The opened transport-security stage is unavailable.")?;
    let name: Vec<u16> = destination.as_os_str().encode_wide().chain(Some(0)).collect();
    let name_bytes = (name.len() - 1).checked_mul(std::mem::size_of::<u16>())
        .ok_or("The transport-security path is too long.")?;
    let offset = std::mem::offset_of!(FileRenameInfo, file_name);
    let buffer_bytes = offset.checked_add(name.len() * std::mem::size_of::<u16>())
        .ok_or("The transport-security path is too long.")?;
    let name_bytes: u32 = name_bytes.try_into().map_err(|_| "The transport-security path is too long.")?;
    let buffer_len: u32 = buffer_bytes.try_into().map_err(|_| "The transport-security path is too long.")?;
    let mut buffer = vec![0u64; buffer_bytes.div_ceil(std::mem::size_of::<u64>())];
    let info = buffer.as_mut_ptr().cast::<FileRenameInfo>();
    unsafe {
        (*info).replace_if_exists = 1;
        (*info).root_directory = std::ptr::null_mut();
        (*info).file_name_length = name_bytes;
        std::ptr::copy_nonoverlapping(name.as_ptr(),
            std::ptr::addr_of_mut!((*info).file_name).cast::<u16>(), name.len());
    }
    // The stage pathname may now name a different file. Move only the opened
    // browser-owned profile bytes and leave that replacement untouched.
    if unsafe { SetFileInformationByHandle(file.as_raw_handle(), 3, info.cast(), buffer_len) } == 0 {
        return Err(format!("Cannot replace the transport-security store: {}", std::io::Error::last_os_error()));
    }
    temporary.installed = true;
    Ok(())
}


struct OwnedPath { path: PathBuf, file: Option<File>, installed: bool }
impl Drop for OwnedPath {
    fn drop(&mut self) {
        #[cfg(windows)]
        if let Some(file) = self.file.take() {
            if !self.installed {
                // A later occupant of the old sidecar pathname is unrelated.
                let _ = remove_owned_sidecar_file(&file);
            }
        }
        #[cfg(not(windows))]
        {
            self.file.take();
            if !self.installed { let _ = fs::remove_file(&self.path); }
        }
    }
}

fn commit_store(durable: &mut Durable, entries: &BTreeMap<String, Entry>, clear_epoch: u64,
    wall: Duration, steady: Instant) -> Result<(), String> {
    commit_store_after_check(durable, entries, clear_epoch, wall, steady, || {})
}

fn commit_store_after_check(durable: &mut Durable, entries: &BTreeMap<String, Entry>, clear_epoch: u64,
    wall: Duration, steady: Instant, after_check: impl FnOnce()) -> Result<(), String> {
    commit_store_after_stage(durable, entries, clear_epoch, wall, steady, after_check, || {})
}

fn commit_store_after_stage(durable: &mut Durable, entries: &BTreeMap<String, Entry>, clear_epoch: u64,
    wall: Duration, steady: Instant, after_check: impl FnOnce(), after_stage: impl FnOnce()) -> Result<(), String> {
    let generation = durable.generation.checked_add(1)
        .ok_or("The transport-security generation is exhausted.")?;
    let encoded = encode_store(entries, generation, clear_epoch, wall, steady)?;
    let parent = durable.path.parent().ok_or("The transport-security store has no parent folder.")?;
    fs::create_dir_all(parent).map_err(|error| format!("Cannot create the transport-security folder: {error}"))?;
    #[cfg(windows)]
    let selected_parent = fs::canonicalize(parent)
        .map_err(|error| format!("Cannot resolve selected transport-security folder: {error}"))?;
    after_check();
    let lock_path = sibling(&durable.path, ".lock");
    #[cfg(windows)]
    let lock = crate::profile::abandoned_save_files::create_lock(&lock_path, create_owned_sidecar_file);
    #[cfg(not(windows))]
    let lock = crate::profile::abandoned_save_files::create_lock(&lock_path,
        |path| OpenOptions::new().write(true).create_new(true).open(path));
    let lock = lock.map_err(|error| format!("Cannot lock the transport-security store: {error}"))?;
    let _lock = OwnedPath { path: lock_path, file: Some(lock), installed: false };
    #[cfg(windows)]
    ensure_hsts_writer_parent(_lock.file.as_ref().unwrap(), &selected_parent)?;
    if read_snapshot(&durable.path)? != durable.original {
        return Err("The transport-security store changed before this update.".into());
    }
    let mut random = [0u8; 8];
    crate::random::fill(&mut random)?;
    let temporary_path = sibling(&durable.path, &format!(".tmp-{}-{:016x}", std::process::id(), u64::from_le_bytes(random)));
    #[cfg(windows)]
    let output = create_owned_sidecar_file(&temporary_path);
    #[cfg(not(windows))]
    let output = {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        { use std::os::unix::fs::OpenOptionsExt; options.mode(0o600); }
        options.open(&temporary_path)
    };
    let output = output.map_err(|error| format!("Cannot create the staged transport-security store: {error}"))?;
    let mut temporary = OwnedPath { path: temporary_path, file: Some(output), installed: false };
    let output = temporary.file.as_mut().ok_or("The staged transport-security store is unavailable.")?;
    #[cfg(windows)]
    ensure_hsts_writer_parent(output, &selected_parent)?;
    output.write_all(&encoded).and_then(|()| output.sync_all())
        .map_err(|error| format!("Cannot finish saving transport-security state: {error}"))?;
    // On Windows the DELETE-capable handle stays open through rename so
    // failed cleanup can remove only the stage opened by this writer.
    #[cfg(not(windows))]
    temporary.file.take();
    if read_snapshot(&durable.path)? != durable.original {
        return Err("The transport-security store changed during this update.".into());
    }
    after_stage();
    #[cfg(windows)]
    install_owned_stage(&mut temporary, &durable.path)?;
    #[cfg(not(windows))]
    {
        fs::rename(&temporary.path, &durable.path)
            .map_err(|error| format!("Cannot replace the transport-security store: {error}"))?;
        temporary.installed = true;
    }
    if read_snapshot(&durable.path)? != Some(encoded.clone()) {
        return Err("The transport-security store readback differs from its committed generation.".into());
    }
    durable.original = Some(encoded);
    durable.generation = generation;
    Ok(())
}

#[cfg(test)]
#[path = "http_hsts_tests.rs"]
mod tests;
