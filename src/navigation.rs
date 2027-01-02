//! Local-file and HTTP(S) locations with separate trust boundaries.
//! Explicit file addresses may establish a new content root; file references
//! cannot escape it, including through symlinks. Web references never access
//! local files. Queries are supported for web URLs and rejected for local files.

use crate::url::{self, HttpUrl};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

/// A full Location change is distinct from access to another document.
/// Only an HTTPS document can initiate a cross-origin navigation. Restrict
/// the destination to an HTTPS DNS name on the standard port. The connector
/// separately checks the actual resolved addresses before connecting.
pub(crate) fn secure_location_target(secure: bool, target: &HttpUrl) -> bool {
    let host = target.host.trim_end_matches('.');
    secure && target.secure && target.port == 443
        && host.parse::<std::net::IpAddr>().is_err()
        && crate::public_suffix::registrable_domain(host).is_some()
        && !["localhost", "local", "internal", "home.arpa"].iter().any(|suffix| {
            host == *suffix || host.strip_suffix(suffix).is_some_and(|prefix| prefix.ends_with('.'))
        })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location {
    pub path: Option<PathBuf>,
    pub url: Option<HttpUrl>,
    /// Serialized fragment without its separator. An empty string represents a trailing '#'.
    pub fragment: Option<String>,
    pub root: Option<PathBuf>,
}
crate::wire::wire!(struct Location { path, url, fragment, root });

impl Location {
    /// Whether two documents from these addresses can be the same one at two
    /// moments. A document can change its address only inside of its origin,
    /// and that of a file only by its fragment.
    pub(crate) fn same_source(&self, other: &Self) -> bool {
        match (&self.url, &other.url) {
            (Some(own), Some(other)) => own.same_origin(other),
            (None, None) => self.path == other.path && self.root == other.root,
            _ => false,
        }
    }

    /// Whether a document from here may ask for that address at all. No
    /// document reaches a file, except a local one in its own folder. The home
    /// page is open to local ones.
    pub(crate) fn may_name(&self, other: &Self) -> bool {
        other.url.is_some() || self.url.is_none() && (other.path.is_none() || self.root == other.root)
    }

    pub(crate) fn payload_bytes(&self) -> usize {
        self.path.as_ref().map_or(0, |path| path.capacity())
            .saturating_add(self.root.as_ref().map_or(0, |path| path.capacity()))
            .saturating_add(self.fragment.as_ref().map_or(0, String::capacity))
            .saturating_add(self.url.as_ref().map_or(0, |url|
                url.host.capacity().saturating_add(url.path.capacity())
                    .saturating_add(url.query.as_ref().map_or(0, String::capacity))))
    }

    pub fn home() -> Self {
        Self {
            path: None,
            url: None,
            fragment: None,
            root: None,
        }
    }

    /// A file URI keeps spaces, percent signs, and literal '#' filename characters
    /// distinct from navigation syntax when this value is entered again.
    pub fn display(&self) -> String {
        let mut value = match (&self.url, &self.path) {
            (Some(url), _) => url.display(),
            (None, None) => "about:home".to_owned(),
            (None, Some(path)) => {
                let value = path.to_string_lossy();
                #[cfg(windows)]
                let value = value.replace('\\', "/");
                if value.starts_with('/') {
                    format!("file://{}", percent_encode_path(&value))
                } else {
                    format!("file:///{}", percent_encode_path(&value))
                }
            }
        };
        if let Some(fragment) = &self.fragment {
            value.push('#');
            value.push_str(fragment);
        }
        value
    }
}

/// Open a path explicitly selected by the user, with its parent as the new root.
pub fn explicit(path: &Path) -> Result<Location, String> {
    let path = canonical_file(path)?;
    let root = path
        .parent()
        .ok_or_else(|| "The file has no parent folder.".to_owned())?
        .to_path_buf();
    Ok(Location {
        path: Some(path),
        url: None,
        fragment: None,
        root: Some(root),
    })
}

/// Validate a saved address without probing disk or making a request. Bookmarks
/// must remain readable when their local file is temporarily unavailable.
/// Stored addresses are absolute; opening one still uses normal navigation and
/// re-establishes/checks its file boundary at that time.
pub fn stored_address(input: &str) -> Result<String, String> {
    if input.len() > 16 * 1024 || input.chars().any(char::is_control) {
        return Err(
            "Saved addresses must be at most 16 KiB and contain no control characters.".into(),
        );
    }
    let input = input.trim();
    let location = if starts_web_url(input) {
        web_location(url::parse(input)?)
    } else {
        let (reference, fragment) = split_reference(input)?;
        if reference.eq_ignore_ascii_case("about:home") {
            Location {
                fragment,
                ..Location::home()
            }
        } else {
            if !starts_file_uri(reference) {
                return Err("Saved addresses require http://, https://, an absolute file:// address, or about:home.".into());
            }
            let path = file_uri_path(reference)?;
            Location {
                root: path.parent().map(Path::to_path_buf),
                path: Some(path),
                url: None,
                fragment,
            }
        }
    };
    let display = location.display();
    if display.len() > 16 * 1024 {
        return Err("Encoded saved addresses must be at most 16 KiB.".into());
    }
    Ok(display)
}

/// Address-bar input accepts about:home, local paths, file:// and HTTP(S) URLs.
/// A bare dotted host, localhost, IP address or host:port defaults to HTTPS.
/// Explicit paths and existing local files take precedence over that shorthand.
/// Raw paths preserve '%' literally; URI paths and fragments use UTF-8 percent
/// escapes. Matching quotes make a raw path literal, including '#' characters.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum AddressIntent { Navigate, Search }

/// Classify before navigation, never as a fallback after a failure. Only the
/// address bar uses this policy; links, forms and scripts keep address/resolve.
pub fn address_intent(input: &str, current: &Location) -> Result<AddressIntent,String> {
    if input.len()>16*1024 || input.chars().any(char::is_control) {
        return Err("Address input exceeds 16 KiB or contains control characters.".into());
    }
    let input=input.trim();
    if input.is_empty() { return Err("Enter a search or address.".into()); }
    let path_syntax=|value:&str|value.starts_with(['/', '\\']) || value=="." || value==".."
        || value.starts_with("./") || value.starts_with("../") || value.contains('\\')
        || value.as_bytes().get(1)==Some(&b':') && value.as_bytes()[0].is_ascii_alphabetic();
    if let Some(inner)=quoted_path(input) {
        let literal=Path::new(inner);
        let exists=validate_local_path(literal).is_ok() && address_path(literal,current).is_file();
        return Ok(if path_syntax(inner) || exists || starts_web_url(inner) || starts_file_uri(inner) {
            AddressIntent::Navigate
        } else {AddressIntent::Search});
    }
    if path_syntax(input) || input.starts_with(['#','[']) || input.parse::<std::net::IpAddr>().is_ok() || existing_address_file(input,current) {
        return Ok(AddressIntent::Navigate);
    }
    let first=input.split_whitespace().next().unwrap_or("").trim_start_matches('-');
    if first.split_once(':').is_some_and(|(name,_)|["site","filetype","ext","intitle","inurl","intext","allintitle","allinurl","allintext","related","cache","define","before","after"].iter().any(|op|name.eq_ignore_ascii_case(op))) {
        return Ok(AddressIntent::Search);
    }
    if input.contains("://") || input.split_once(':').is_some_and(|(scheme,_)|!scheme.is_empty()
        && scheme.as_bytes()[0].is_ascii_alphabetic() && scheme.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'+'|b'-'|b'.'))) {
        return Ok(AddressIntent::Navigate);
    }
    if !input.chars().any(char::is_whitespace) && (bare_web_address(input) || input.starts_with('[') || input.contains('/')) {
        return Ok(AddressIntent::Navigate);
    }
    Ok(AddressIntent::Search)
}

pub fn address(input: &str, current: &Location) -> Result<Location, String> {
    if input.chars().any(char::is_control) {
        return Err("Addresses cannot contain control characters.".to_owned());
    }
    if starts_web_url(input.trim()) {
        return Ok(web_location(url::parse(input)?));
    }
    if input.trim().starts_with('#') {
        if let Some(url) = &current.url {
            return Ok(web_location(url.resolve(input)?));
        }
    }
    let input = input.trim();
    if input.is_empty() {
        return Err("Enter a website address, a local file path, or about:home.".to_owned());
    }
    if let Some(path) = quoted_path(input) {
        let location = explicit(&address_path(Path::new(path), current))?;
        return Ok(preserve_current_root(location, current));
    }
    if bare_web_address(input) && !existing_address_file(input, current) {
        return Ok(web_location(url::parse(&format!("https://{input}"))?));
    }
    let (reference, fragment) = split_reference(input)?;
    if reference.eq_ignore_ascii_case("about:home") {
        return Ok(Location {
            fragment,
            ..Location::home()
        });
    }
    if reference.is_empty() {
        return Ok(Location {
            fragment,
            ..current.clone()
        });
    }
    let path = if starts_file_uri(reference) {
        file_uri_path(reference)?
    } else {
        validate_local_path(Path::new(reference))?;
        PathBuf::from(reference)
    };
    let mut location = explicit(&address_path(&path, current))?;
    location.fragment = fragment;
    Ok(preserve_current_root(location, current))
}

/// Only user-entered addresses use this heuristic. Document links still use
/// strict URL resolution, so a relative link such as `other.html` stays relative.
fn bare_web_address(input: &str) -> bool {
    let bytes = input.as_bytes();
    if input.starts_with(['/', '\\', '.'])
        || input.contains('\\')
        || input.contains("://")
        || (bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':')
    {
        return false;
    }
    let authority = input.split(['/', '?', '#']).next().unwrap_or("");
    if authority.starts_with('[') {
        // The URL parser validates brackets, the IPv6 address and any port.
        return true;
    }
    let (host, port) = authority
        .rsplit_once(':')
        .map_or((authority, None), |(host, port)| (host, Some(port)));
    host.contains('.')
        || host.eq_ignore_ascii_case("localhost")
        || port.is_some_and(|port| {
            !host.is_empty() && !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit())
        })
}

fn existing_address_file(input: &str, current: &Location) -> bool {
    let reference = input.split(['?', '#']).next().unwrap_or("");
    let path = Path::new(reference);
    validate_local_path(path).is_ok() && address_path(path, current).is_file()
}

fn preserve_current_root(mut location: Location, current: &Location) -> Location {
    // Re-entering the displayed address of a linked child page must not suddenly
    // exclude its parent stylesheets or sibling links by narrowing its root.
    if location.path == current.path {
        location.root = current.root.clone();
    }
    location
}

/// Resolve a document link or asset without widening its original content root.
/// Queries such as image.bmp?v=2 are rejected rather than silently discarded.
/// URL selection/reflection only: no existence check, new root, open or authority.
/// Callers MUST separately use resolve/local-file protection before resource IO.
pub(crate) fn selection_url(input:&str,current:&Location)->Result<String,String>{
    if let Some(url)=&current.url{return Ok(web_location(url.resolve(input)?).display());}
    if starts_web_url(input.trim()){return Ok(web_location(url::parse(input)?).display());}
    let (reference,fragment)=split_reference(input.trim())?;
    if reference.is_empty(){let mut selected=current.clone();selected.fragment=fragment;return Ok(selected.display());}
    if reference.eq_ignore_ascii_case("about:home"){return Ok(Location {fragment,..Location::home()}.display());}
    let path=if starts_file_uri(reference){file_uri_path(reference)?}else{let decoded=percent_decode(reference)?;validate_local_path(Path::new(&decoded))?;PathBuf::from(decoded)};
    let source=current.path.as_ref().ok_or("A local URL selection requires the document path.")?;
    let candidate=if path.is_absolute(){path}else{source.parent().ok_or("The local document has no parent folder.")?.join(path)};
    let mut lexical=PathBuf::new();
    for part in candidate.components(){match part{std::path::Component::CurDir=>{},std::path::Component::ParentDir=>{if lexical.file_name().is_some(){lexical.pop();}},part=>lexical.push(part.as_os_str())}}
    validate_local_path(&lexical)?;
    Ok(Location {path:Some(lexical),url:None,fragment,root:current.root.clone()}.display())
}

pub fn resolve(input: &str, current: &Location) -> Result<Location, String> {
    if let Some(url) = &current.url {
        return Ok(web_location(url.resolve(input)?));
    }
    // Local pages may offer explicit web links. Automatic asset policy belongs
    // to the caller, which can forbid file-to-network resource requests.
    if starts_web_url(input.trim()) {
        return Ok(web_location(url::parse(input)?));
    }
    let (reference, fragment) = split_reference(input.trim())?;
    if reference.is_empty() {
        return Ok(Location {
            fragment,
            ..current.clone()
        });
    }
    if reference.eq_ignore_ascii_case("about:home") {
        return Ok(Location {
            fragment,
            ..Location::home()
        });
    }
    let source = current
        .path
        .as_ref()
        .ok_or_else(|| "Open a local file before following file links.".to_owned())?;
    let root = current
        .root
        .as_ref()
        .ok_or_else(|| "The current document has no content root.".to_owned())?;
    let path = if starts_file_uri(reference) {
        file_uri_path(reference)?
    } else {
        let decoded = percent_decode(reference)?;
        validate_local_path(Path::new(&decoded))?;
        PathBuf::from(decoded)
    };
    let candidate = if path.is_absolute() {
        path
    } else {
        source
            .parent()
            .ok_or_else(|| "The current document has no parent folder.".to_owned())?
            .join(path)
    };
    Ok(Location {
        path: Some(crate::loader::page_files::place(&candidate, root)?),
        url: None,
        fragment,
        root: Some(root.clone()),
    })
}

pub(crate) const OUTSIDE: &str = "That file is outside this document's content folder. Open it explicitly to use it.";

/// The real place of a file, which has to be in this folder. Nothing tells
/// whether there is a file anywhere else.
pub(crate) fn file_in_folder(file: &Path, folder: &Path) -> Result<PathBuf, String> {
    match canonical_file(file) {
        Ok(place) if place.starts_with(folder) => Ok(place),
        Err(error) if names_inside(file, folder) => Err(error),
        _ => Err(OUTSIDE.to_owned()),
    }
}

/// Whether a path leads into the folder by its names alone.
fn names_inside(file: &Path, folder: &Path) -> bool {
    use std::path::Component;
    let mut names = PathBuf::new();
    for part in file.components() {
        match part { Component::ParentDir => { names.pop(); } Component::CurDir => {} part => names.push(part) }
    }
    names.starts_with(folder)
}

fn web_location((url, fragment): (HttpUrl, Option<String>)) -> Location {
    Location {
        path: None,
        url: Some(url),
        fragment,
        root: None,
    }
}

fn starts_web_url(input: &str) -> bool {
    input
        .get(..7)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("http://"))
        || input
            .get(..8)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("https://"))
}

/// Read only a regular local file, and never allocate based on its reported size.
pub fn read_limited(path: &Path, limit: usize) -> Result<Vec<u8>, String> {
    read_limited_open(open_local_file(path)?, limit)
}

/// Read a resolved local resource under its selected document content root.
pub fn read_limited_location(location: &Location, limit: usize) -> Result<Vec<u8>, String> {
    let path = location.path.as_ref().ok_or("This resource has no local file path.")?;
    let root = location.root.as_ref().ok_or("This resource has no content root.")?;
    let bytes = read_limited_open(open_local_file_in_root(path, root)?, limit)?;
    if compressed_drawing(path) { unpacked(&bytes, limit) } else { Ok(bytes) }
}

/// Whether a local file is an SVG file that gzip has made smaller. It has no
/// response whose fields could tell, so the name does.
/// https://www.w3.org/TR/SVG2/conform.html#ConformingSVGInterpreters
pub(crate) fn compressed_drawing(path: &Path) -> bool {
    path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("svgz"))
}

/// The limit of a file counts for what it unpacks to as well.
fn unpacked(bytes: &[u8], limit: usize) -> Result<Vec<u8>, String> {
    crate::compression::gzip(bytes, limit, &|| Ok(())).map_err(|error| format!("Cannot unpack this compressed SVG file: {error}"))
}

fn read_limited_open(file: File, limit: usize) -> Result<Vec<u8>, String> {
    let maximum = u64::try_from(limit)
        .ok()
        .and_then(|value| value.checked_add(1))
        .ok_or_else(|| "The requested file size limit is too large.".to_owned())?;
    let mut bytes = Vec::new();
    file.take(maximum)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("Cannot read file: {error}"))?;
    if bytes.len() > limit {
        return Err(format!("This file exceeds the {limit}-byte size limit."));
    }
    Ok(bytes)
}

/// Shared regular-file/path checks for bounded and cancellable readers.
pub(crate) fn open_local_file(path: &Path) -> Result<File, String> {
    #[cfg(windows)]
    let file = {
        use std::os::windows::fs::OpenOptionsExt;
        // Preserve the local path checks, then open the original final entry
        // itself. It may have become a symlink since document resolution.
        canonical_file(path)?;
        std::fs::OpenOptions::new().read(true)
            .custom_flags(0x0020_0000) // FILE_FLAG_OPEN_REPARSE_POINT
            .open(path)
    };
    #[cfg(not(windows))]
    let file = {
        let path = canonical_file(path)?;
        File::open(&path)
    };
    let file = file.map_err(|error| format!("Cannot open file: {error}"))?;
    let metadata = file.metadata().map_err(|error| format!("Cannot inspect file: {error}"))?;
    #[cfg(windows)]
    if {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & 0x400 != 0 // FILE_ATTRIBUTE_REPARSE_POINT
    } {
        return Err("Choose a regular local file.".to_owned());
    }
    if !metadata.is_file() {
        return Err("Choose a regular local file.".to_owned());
    }
    Ok(file)
}

/// On Windows, bind the opened file rather than a later pathname lookup to the selected root.
/// Other platforms still recheck the path after open; their handle binding remains separate work.
pub(crate) fn open_local_file_in_root(path: &Path, root: &Path) -> Result<File, String> {
    let file = open_local_file(path)?;
    #[cfg(windows)]
    let opened = opened_local_path(&file)?;
    #[cfg(not(windows))]
    let opened = fs::canonicalize(path).map_err(|error| format!("Cannot resolve opened file: {error}"))?;
    let opened = normalize_canonical(opened)?;
    validate_local_path(&opened)?;
    if !opened.starts_with(root) {
        return Err(OUTSIDE.to_owned());
    }
    Ok(file)
}

#[cfg(windows)]
fn opened_local_path(file: &File) -> Result<PathBuf, String> {
    use std::ffi::{c_void, OsString};
    use std::os::windows::ffi::OsStringExt;
    use std::os::windows::io::AsRawHandle;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetFinalPathNameByHandleW(file: *mut c_void, path: *mut u16, length: u32, flags: u32) -> u32;
    }
    let mut path = vec![0u16; 512];
    loop {
        let length = unsafe { GetFinalPathNameByHandleW(file.as_raw_handle(), path.as_mut_ptr(), path.len() as u32, 0) } as usize;
        if length == 0 {
            return Err(format!("Cannot resolve opened file: {}", std::io::Error::last_os_error()));
        }
        if length < path.len() {
            return Ok(PathBuf::from(OsString::from_wide(&path[..length])));
        }
        if length > 32768 {
            return Err("The opened file path is too long.".into());
        }
        path.resize(length + 1, 0);
    }
}

fn address_path(path: &Path, current: &Location) -> PathBuf {
    if path.is_absolute() {
        return path.to_path_buf();
    }
    current
        .path
        .as_ref()
        .and_then(|source| source.parent())
        .map(|parent| parent.join(path))
        .unwrap_or_else(|| path.to_path_buf())
}

fn quoted_path(input: &str) -> Option<&str> {
    if input.len() >= 2 {
        let first = input.as_bytes()[0];
        if matches!(first, b'\'' | b'"') && input.as_bytes()[input.len() - 1] == first {
            return Some(&input[1..input.len() - 1]);
        }
    }
    None
}

fn split_reference(input: &str) -> Result<(&str, Option<String>), String> {
    let (path, fragment) = input.split_once('#')
        .map_or((input, None), |(path, fragment)| (path, Some(fragment)));
    if path.contains('?') {
        return Err("Queries are not supported for local files in this build.".to_owned());
    }
    let serialized = fragment.map(|fragment| {
        url::serialize_fragment(fragment, fragment.len().saturating_mul(3))
            .ok_or_else(|| "The local fragment is too large to serialize.".to_owned())
    }).transpose()?;
    Ok((path, serialized))
}

/// The text that a fragment names. A percent sign without two digits stands for
/// itself, and bytes that are no UTF-8 become U+FFFD, so nothing here fails.
/// https://html.spec.whatwg.org/multipage/browsing-the-web.html#find-a-potential-indicated-element
pub(crate) fn decode_fragment(fragment: &str) -> String {
    let bytes = fragment.as_bytes();
    let digit = |at: usize| bytes.get(at).copied().and_then(hex_value);
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        match (bytes[at], digit(at + 1), digit(at + 2)) {
            (b'%', Some(high), Some(low)) => { decoded.push(high * 16 + low); at += 3; }
            (byte, ..) => { decoded.push(byte); at += 1; }
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum IndicatedPart {
    Top,
    Element(usize),
    Missing,
}

pub(crate) fn indicated_part(
    document: &crate::html::Document,
    fragment: &str,
    check: impl Fn() -> Result<(), String>,
) -> Result<IndicatedPart, String> {
    if fragment.is_empty() { return Ok(IndicatedPart::Top); }
    if let Some(node) = document.indicated_fragment_element(fragment, &check)? {
        return Ok(IndicatedPart::Element(node));
    }
    let decoded;
    let candidate = if fragment.contains('%') {
        decoded = decode_fragment(fragment);
        if let Some(node) = document.indicated_fragment_element(&decoded, &check)? {
            return Ok(IndicatedPart::Element(node));
        }
        decoded.as_str()
    } else {
        fragment
    };
    Ok(if candidate.eq_ignore_ascii_case("top") { IndicatedPart::Top } else { IndicatedPart::Missing })
}

fn starts_file_uri(input: &str) -> bool {
    input
        .get(..7)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("file://"))
}

fn file_uri_path(input: &str) -> Result<PathBuf, String> {
    let rest = &input[7..];
    let encoded_path = if rest.starts_with('/') {
        rest
    } else {
        let (host, _) = rest
            .split_once('/')
            .ok_or_else(|| "Use a file URI with an absolute local path.".to_owned())?;
        if !host.eq_ignore_ascii_case("localhost") {
            return Err("Network file locations are not supported.".to_owned());
        }
        &rest[host.len()..]
    };
    let decoded = percent_decode(encoded_path)?;
    #[cfg(windows)]
    let decoded = {
        let bytes = decoded.as_bytes();
        if bytes.len() >= 4
            && bytes[0] == b'/'
            && bytes[1].is_ascii_alphabetic()
            && bytes[2] == b':'
            && matches!(bytes[3], b'/' | b'\\')
        {
            decoded[1..].to_owned()
        } else {
            decoded
        }
    };
    let path = PathBuf::from(decoded);
    validate_local_path(&path)?;
    if !path.is_absolute() {
        return Err("A file URI must identify an absolute local path.".to_owned());
    }
    Ok(path)
}

fn validate_local_path(path: &Path) -> Result<(), String> {
    let value = path.as_os_str().to_string_lossy();
    let bytes = value.as_bytes();
    if bytes.contains(&0) {
        return Err("File paths cannot contain NUL characters.".to_owned());
    }
    if bytes.len() >= 2 && is_separator(bytes[0]) && is_separator(bytes[1]) {
        return Err("Network and device paths are not supported.".to_owned());
    }
    if value.starts_with("\\??\\") || value.starts_with("/??/") {
        return Err("Device paths are not supported.".to_owned());
    }
    if let Some(colon) = bytes.iter().position(|byte| *byte == b':') {
        if colon != 1 || !bytes[0].is_ascii_alphabetic() {
            return Err(
                "Use a local path, file://, http://, https://, or about:home address.".to_owned(),
            );
        }
        if bytes.len() < 3 || !is_separator(bytes[2]) {
            return Err("Use an absolute drive path such as C:\\folder\\page.html.".to_owned());
        }
        #[cfg(not(windows))]
        return Err("Windows drive paths are unavailable on this platform.".to_owned());
    }
    #[cfg(windows)]
    validate_windows_components(path)?;
    Ok(())
}

fn is_separator(byte: u8) -> bool {
    matches!(byte, b'/' | b'\\')
}

/// The real place of a regular file. Whoever opens one comes here first, and a
/// page process does neither.
fn canonical_file(path: &Path) -> Result<PathBuf, String> {
    if crate::loader::page_files::away() { return Err("A page process opens no files.".to_owned()); }
    validate_local_path(path)?;
    let canonical =
        fs::canonicalize(path).map_err(|error| format!("Cannot resolve file: {error}"))?;
    let canonical = normalize_canonical(canonical)?;
    validate_local_path(&canonical)?;
    if !fs::metadata(&canonical)
        .map_err(|error| format!("Cannot inspect file: {error}"))?
        .is_file()
    {
        return Err("Choose a regular local file.".to_owned());
    }
    Ok(canonical)
}

#[cfg(not(windows))]
fn normalize_canonical(path: PathBuf) -> Result<PathBuf, String> {
    Ok(path)
}

#[cfg(windows)]
fn normalize_canonical(path: PathBuf) -> Result<PathBuf, String> {
    use std::path::{Component, Prefix};
    let mut components = path.components();
    let Some(Component::Prefix(prefix)) = components.next() else {
        return Err("The resolved file has no local drive.".to_owned());
    };
    let drive = match prefix.kind() {
        Prefix::Disk(drive) | Prefix::VerbatimDisk(drive) => drive,
        _ => return Err("The resolved file is a network or device path.".to_owned()),
    };
    // Rebuild from OsStr components, preserving Unicode and native UTF-16 data.
    // Reject names whose meaning changes when the internal \\?\ prefix is removed.
    validate_windows_components(&path)?;
    let mut normalized = PathBuf::from(format!("{}:\\", char::from(drive)));
    for component in components {
        match component {
            Component::RootDir => {}
            Component::Normal(name) => normalized.push(name),
            _ => return Err("The resolved path contains unsupported components.".to_owned()),
        }
    }
    Ok(normalized)
}

#[cfg(windows)]
fn validate_windows_components(path: &Path) -> Result<(), String> {
    use std::path::{Component, Prefix};
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => match prefix.kind() {
                Prefix::Disk(_) | Prefix::VerbatimDisk(_) => {}
                _ => return Err("Network and device paths are not supported.".to_owned()),
            },
            Component::Normal(name) => {
                let name = name.to_string_lossy();
                if name.ends_with([' ', '.']) || name.contains(':') {
                    return Err(
                        "Device-style filenames and alternate data streams are not supported."
                            .to_owned(),
                    );
                }
                let base = name.split('.').next().unwrap_or("").to_ascii_uppercase();
                let reserved = matches!(
                    base.as_str(),
                    "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
                ) || ["COM", "LPT"].iter().any(|prefix| {
                    base.strip_prefix(*prefix).is_some_and(|suffix| {
                        matches!(
                            suffix,
                            "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                        )
                    })
                });
                if reserved {
                    return Err("Windows device names cannot be opened as documents.".to_owned());
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn percent_decode(input: &str) -> Result<String, String> {
    let bytes = input.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let byte = if bytes[index] == b'%' {
            let high = bytes.get(index + 1).and_then(|byte| hex_value(*byte));
            let low = bytes.get(index + 2).and_then(|byte| hex_value(*byte));
            let (Some(high), Some(low)) = (high, low) else {
                return Err("A percent escape must contain two hexadecimal digits.".to_owned());
            };
            index += 3;
            high * 16 + low
        } else {
            let byte = bytes[index];
            index += 1;
            byte
        };
        if byte == 0 {
            return Err("Locations cannot contain NUL characters.".to_owned());
        }
        decoded.push(byte);
    }
    String::from_utf8(decoded)
        .map_err(|_| "Percent escapes must encode valid UTF-8 text.".to_owned())
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn percent_encode_path(input: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut encoded = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric()
            || matches!(byte, b'-' | b'.' | b'_' | b'~' | b'/' | b':')
        {
            encoded.push(char::from(byte));
        } else {
            encoded.push('%');
            encoded.push(char::from(HEX[usize::from(byte >> 4)]));
            encoded.push(char::from(HEX[usize::from(byte & 15)]));
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    struct Folder(PathBuf);
    #[test]
    fn selected_media_url_does_not_require_existence_or_grant_file_authority(){
        let folder=Folder::new();let page=folder.file("page.html",b"page");let base=explicit(&page).unwrap();
        let selected=selection_url("missing%20clip.ivf#frame",&base).unwrap();
        assert!(selected.ends_with("missing%20clip.ivf#frame"),"{selected}");
        assert!(resolve("missing%20clip.ivf#frame",&base).is_err());
        assert!(selection_url("../outside.ivf",&base).is_ok());assert!(resolve("../outside.ivf",&base).is_err());
        assert!(selection_url("clip.ivf?unsupported=query",&base).is_err());
        assert_eq!(selection_url("../b?q=1#x",&address("https://example.test/a/file",&Location::home()).unwrap()).unwrap(),"https://example.test/b?q=1#x");
    }

    #[test]
    fn address_search_intent_keeps_explicit_failures_local_and_preserves_files() {
        let folder=Folder::new();
        let page=folder.file("page.html",b"page");
        folder.file("existing note.html",b"local");folder.file("local.test",b"local");folder.file("report#2026.html",b"literal");
        let current=explicit(&page).unwrap();
        for input in ["cupcake recipes","youtube","cheetos","meow","crazy html","ponies","C++ & C#","café 🦀","100%","\"quoted ordinary phrase\"","hello.world phrase",".NET tutorial","site:rust-lang.org ownership","-filetype:pdf"] {
            assert_eq!(address_intent(input,&current).unwrap(),AddressIntent::Search,"{input}");
        }
        for input in ["https://example.test/a?q=x#f","HTTP://example.test/","example.test","localhost","127.0.0.1:8080/a","[::1]:80/","2001:db8::abcd","[::1] bad","machine:8080","about:home","#part","./missing.html","folder/missing.html","C:\\missing folder\\a.html","\\\\server\\share\\page.html","file:///C:/missing.html","existing note.html","\"existing note.html\"","local.test","https:/broken","http://[broken","ftp://example.test/","mailto:private@example.test","javascript:alert(1)","localhost:bad","example.test:99999","http://user@example.test/","\"C:\\missing folder\\a.html\""] {
            assert_eq!(address_intent(input,&current).unwrap(),AddressIntent::Navigate,"{input}");
        }
        for input in ["","   ","a\nb","\0"] {assert!(address_intent(input,&current).is_err(),"{input:?}");}
        assert!(address_intent(&"x".repeat(16385),&current).is_err());
        assert_eq!(address_intent("\"report#2026.html\"",&current).unwrap(),AddressIntent::Navigate);
        assert_eq!(address("\"report#2026.html\"",&current).unwrap().path.unwrap().file_name().unwrap(),"report#2026.html");
        assert!(resolve("file:///C:/page.html",&address("https://example.test/",&Location::home()).unwrap()).is_err());
    }

    impl Folder {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "chezcat-navigation-{}-{stamp}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }

        fn file(&self, relative: &str, bytes: &[u8]) -> PathBuf {
            let path = self.0.join(relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, bytes).unwrap();
            path
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn percent_escapes_are_strict_utf8_and_plus_stays_literal() {
        assert_eq!(percent_decode("a+b%20c%E2%98%83").unwrap(), "a+b c☃");
        for invalid in ["%", "%1", "%x1", "%FF", "%C0%AF", "%00"] {
            assert!(percent_decode(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn displayed_locations_round_trip_unicode_and_reserved_filename_characters() {
        let folder = Folder::new();
        let path = folder.file("space # 100% café 😀.html", b"page");
        let mut location = explicit(&path).unwrap();
        location.fragment = Some("heading%20%23%2050%25%20/%20%CE%B1".to_owned());
        assert_eq!(
            address(&location.display(), &Location::home()).unwrap(),
            location
        );
        assert_eq!(
            address(&format!("\"{}\"", path.display()), &Location::home()).unwrap(),
            explicit(&path).unwrap()
        );
        let local_host = location
            .display()
            .replacen("file:///", "file://localhost/", 1);
        assert_eq!(address(&local_host, &Location::home()).unwrap(), location);
    }

    #[test]
    fn raw_addresses_keep_percent_signs_while_document_references_decode_them() {
        let folder = Folder::new();
        let start = explicit(&folder.file("index.html", b"index")).unwrap();
        let percent = explicit(&folder.file("100%20real.html", b"literal percent")).unwrap();
        let spaced = explicit(&folder.file("child page.html", b"space")).unwrap();
        assert_eq!(address("100%20real.html", &start).unwrap(), percent);
        assert_eq!(resolve("100%2520real.html", &start).unwrap(), percent);
        assert_eq!(resolve("child%20page.html", &start).unwrap(), spaced);
    }

    #[test]
    fn document_navigation_retains_its_root_and_rejects_sibling_prefixes() {
        let folder = Folder::new();
        let start = explicit(&folder.file("site/index.html", b"index")).unwrap();
        folder.file("site/nested/detail.html", b"detail");
        let outside = explicit(&folder.file("private.html", b"outside")).unwrap();
        let sibling = explicit(&folder.file("site-other/page.html", b"sibling")).unwrap();
        let nested = resolve("nested/detail.html", &start).unwrap();
        assert_eq!(nested.root, start.root);
        assert_eq!(address(&nested.display(), &nested).unwrap(), nested);
        assert_eq!(resolve("../index.html", &nested).unwrap(), start);
        assert!(resolve("%2e%2e/private.html", &start).is_err());
        assert!(resolve("../../private.html", &nested).is_err());
        assert!(resolve(&outside.display(), &start).is_err());
        assert!(resolve(&sibling.display(), &start).is_err());
        assert_eq!(address("../private.html", &start).unwrap(), outside);
    }

    #[test]
    fn local_fragments_work_but_queries_unsupported_schemes_and_network_files_do_not() {
        let folder = Folder::new();
        let start = explicit(&folder.file("index.html", b"index")).unwrap();
        let empty = resolve("#", &start).unwrap();
        assert_eq!(empty.path, start.path);
        assert_eq!(empty.fragment.as_deref(), Some(""));
        assert_eq!(empty.display(), format!("{}#", start.display()));
        assert_eq!(address(&empty.display(), &start).unwrap(), empty);
        let fragment = resolve("#chapter%20two", &start).unwrap();
        assert_eq!(fragment.path, start.path);
        assert_eq!(fragment.root, start.root);
        assert_eq!(fragment.fragment.as_deref(), Some("chapter%20two"));
        assert_eq!(decode_fragment(fragment.fragment.as_deref().unwrap()), "chapter two");
        assert_eq!(address("about:home#top", &start).unwrap().fragment.as_deref(), Some("top"));
        for invalid in [
            "javascript:alert(1)",
            "data:text/html,hello",
            "file://server/share/page.html",
            "\\\\server\\share\\page.html",
            "/\\server/share/page.html",
            "\\\\?\\C:\\page.html",
            "index.html?x=1",
        ] {
            assert!(resolve(invalid, &start).is_err(), "{invalid}");
            assert!(address(invalid, &start).is_err(), "{invalid}");
        }
    }

    #[test]
    fn a_fragment_with_a_wrong_escape_is_only_a_missing_target() {
        for (fragment, text) in [("100%", "100%"), ("%zz%4", "%zz%4"), ("%41%", "A%"), ("%ff", "\u{fffd}"), ("%C3%A9%c3", "\u{e9}\u{fffd}"), ("%00", "\0")] {
            assert_eq!(decode_fragment(fragment), text, "{fragment}");
        }
        let folder = Folder::new();
        let start = explicit(&folder.file("index.html", b"index")).unwrap();
        let document = crate::html::parse("<p id='100%'>a</p><p id='A%'>b</p><p id='\u{fffd}'>c</p>");
        let part = |fragment: &str| {
            let place = resolve(&format!("#{fragment}"), &start).unwrap();
            assert_eq!(place.path, start.path);
            indicated_part(&document, place.fragment.as_deref().unwrap(), || Ok(())).unwrap()
        };
        let found = |id: &str| IndicatedPart::Element((0..document.nodes.len()).find(|&node| document.attr(node, "id") == Some(id)).unwrap());
        assert_eq!(part("100%"), found("100%"));
        assert_eq!(part("%41%"), found("A%"));
        assert_eq!(part("%ff"), found("\u{fffd}"));
        for missing in ["%", "%zz", "%00"] { assert_eq!(part(missing), IndicatedPart::Missing, "{missing}"); }
    }

    #[test]
    fn explicit_web_addresses_and_file_to_web_links_have_no_local_file_authority() {
        let folder = Folder::new();
        let start = explicit(&folder.file("index.html", b"index")).unwrap();
        let web = address("https://Example.COM/a?q=1#heading%20two", &start).unwrap();
        assert_eq!(web.display(), "https://example.com/a?q=1#heading%20two");
        assert!(web.path.is_none());
        assert!(web.root.is_none());
        assert_eq!(resolve(&web.display(), &start).unwrap(), web);
        assert_eq!(address(&web.display(), &Location::home()).unwrap(), web);
        assert_eq!(address(&start.display(), &web).unwrap(), start);
        assert_eq!(address("about:home", &web).unwrap(), Location::home());
        assert_eq!(
            address("example.com", &Location::home()).unwrap().display(),
            "https://example.com/"
        );
        assert!(address("\nhttp://example.com/", &start).is_err());
    }

    #[test]
    fn user_entered_hosts_default_to_https_but_document_references_do_not() {
        let home = Location::home();
        for (input, expected) in [
            ("google.com", "https://google.com/"),
            (" www.Google.com ", "https://www.google.com/"),
            (
                "google.com/search?q=own+browser#results",
                "https://google.com/search?q=own+browser#results",
            ),
            ("example.com:8443/a", "https://example.com:8443/a"),
            ("localhost", "https://localhost/"),
            ("localhost:8766", "https://localhost:8766/"),
            ("intranet:8443", "https://intranet:8443/"),
            ("127.0.0.1:8766/a", "https://127.0.0.1:8766/a"),
            ("[::1]:8766/a", "https://[::1]:8766/a"),
            ("http://google.com", "http://google.com/"),
        ] {
            let location = address(input, &home).unwrap();
            assert_eq!(location.display(), expected, "{input}");
            assert!(location.path.is_none() && location.root.is_none());
        }
        let current = address("http://example.test/folder/index.html", &home).unwrap();
        assert_eq!(
            resolve("google.com", &current).unwrap().display(),
            "http://example.test/folder/google.com"
        );
        assert_eq!(
            address("#section", &current).unwrap().display(),
            "http://example.test/folder/index.html#section"
        );
        for input in [
            "google.com\n",
            "\rgoogle.com",
            "google.com:0",
            "google.com:65536",
            "[::1",
            "user@google.com",
            "javascript:alert(1)",
            "data:text/html,hello",
            "https:google.com",
        ] {
            assert!(address(input, &home).is_err(), "{input}");
        }
    }

    #[test]
    fn existing_local_files_and_explicit_paths_keep_their_meaning() {
        let folder = Folder::new();
        let current = explicit(&folder.file("index.html", b"index")).unwrap();
        let domain_file = explicit(&folder.file("www.google.com", b"local file")).unwrap();
        let nested = explicit(&folder.file("my.folder/page.html", b"local page")).unwrap();
        assert_eq!(address("www.google.com", &current).unwrap(), domain_file);
        assert_eq!(address("my.folder/page.html", &current).unwrap(), nested);
        assert_eq!(address("./www.google.com", &current).unwrap(), domain_file);
        assert_eq!(
            address("\"www.google.com\"", &current).unwrap(),
            domain_file
        );
        assert_eq!(
            address("index.html#heading", &current).unwrap().fragment.as_deref(),
            Some("heading")
        );
        assert!(address("index.html?query=unsupported", &current).is_err());
        assert!(address("./missing.example", &current)
            .unwrap_err()
            .contains("file"));
        for local in [
            r"C:\\site\\page.html",
            "C:/site/page.html",
            r"\\\\server\\page.html",
            "//server/page.html",
            "../missing.example",
            "./missing.example",
        ] {
            assert!(!bare_web_address(local), "{local}");
        }
    }

    #[test]
    fn web_document_references_cannot_enter_local_or_internal_locations() {
        let web = address("http://example.com/a/page?old=1#old", &Location::home()).unwrap();
        let linked = resolve("../image.bmp?new=2#part", &web).unwrap();
        assert_eq!(linked.display(), "http://example.com/image.bmp?new=2#part");
        assert!(linked.path.is_none());
        assert!(linked.root.is_none());
        assert_eq!(resolve("#new", &web).unwrap().fragment.as_deref(), Some("new"));
        assert_eq!(address("#next", &web).unwrap().fragment.as_deref(), Some("next"));
        assert!(address("#next\r\n", &web).is_err());
        assert_eq!(
            resolve("/etc/passwd", &web).unwrap().url.unwrap().path,
            "/etc/passwd"
        );
        for invalid in [
            "file:///etc/passwd",
            "file://localhost/C:/secret",
            "about:home",
            "C:/secret",
            "C:\\secret",
            "\\\\server\\file",
            "javascript:alert(1)",
            "data:text/html,secret",
        ] {
            assert!(resolve(invalid, &web).is_err(), "{invalid}");
        }
    }

    #[test]
    fn bounded_reads_accept_the_exact_limit_and_reject_directories() {
        let folder = Folder::new();
        let path = folder.file("data.html", b"abc");
        assert_eq!(read_limited(&path, 3).unwrap(), b"abc");
        assert!(read_limited(&path, 2).is_err());
        assert!(read_limited(&folder.0, 100).is_err());
        assert!(explicit(&folder.0).is_err());
        assert!(read_limited(&folder.file("empty.html", b""), 0)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn stored_addresses_are_absolute_bounded_and_need_no_file_to_exist() {
        assert_eq!(
            stored_address("HTTPS://Example.COM:443/a/../b#c").unwrap(),
            "https://example.com/b#c"
        );
        assert_eq!(
            stored_address("ABOUT:HOME#café").unwrap(),
            "about:home#caf%C3%A9"
        );
        let folder = Folder::new();
        let missing = folder.0.join("missing # café.html");
        let location = Location {
            path: Some(missing.clone()),
            url: None,
            fragment: Some("part%202".into()),
            root: Some(folder.0.clone()),
        };
        let address = location.display();
        assert_eq!(stored_address(&address).unwrap(), address);
        assert!(!missing.exists());
        assert!(self::address(&address, &Location::home()).is_err());
        for invalid in [
            "google.com",
            "relative.html",
            "#part",
            "javascript:1",
            "data:text/html,x",
            "file://server/share/page",
            "file:///\\\\server/share/page",
            "https://example.com/\n",
            "https://name:password@example.com/",
        ] {
            assert!(stored_address(invalid).is_err(), "{invalid}");
        }
        assert!(stored_address(&format!("about:home#{}", "é".repeat(6000))).is_err());
    }

    #[test]
    fn compressed_drawings_are_unpacked_within_the_limit() {
        // 100,000 spaces.
        const SPACES: &[u8] = &[31, 139, 8, 0, 0, 0, 0, 0, 2, 255, 237, 193, 49, 1, 0, 0, 0, 194, 160, 42, 235, 159, 210, 26, 30, 64, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 175, 6, 45, 240, 121, 202, 160, 134, 1, 0];
        let folder = Folder::new();
        let start = explicit(&folder.file("site/index.html", b"index")).unwrap();
        for (name, bytes) in [("wide.svgz", SPACES), ("WIDE.SVGZ.SvgZ", SPACES), ("plain.svgz", &b"<svg/>"[..]), ("cut.svgz", &SPACES[..SPACES.len() - 9]), ("none.svgz", b""), ("wide.svg", SPACES), ("wide.gz", SPACES)] {
            folder.file(&format!("site/{name}"), bytes);
        }
        let read = |name: &str, limit: usize| read_limited_location(&resolve(name, &start).unwrap(), limit);
        for name in ["wide.svgz", "WIDE.SVGZ.SvgZ"] {
            assert_eq!(read(name, 100_000).unwrap(), vec![b' '; 100_000]);
            // A small file cannot fill the memory.
            assert!(read(name, 99_999).unwrap_err().starts_with("Cannot unpack"), "{name}");
        }
        for name in ["plain.svgz", "cut.svgz", "none.svgz"] { assert!(read(name, 100_000).unwrap_err().starts_with("Cannot unpack"), "{name}"); }
        // Other names say nothing about gzip.
        for name in ["wide.svg", "wide.gz"] { assert_eq!(read(name, 100_000).unwrap(), SPACES, "{name}"); }
    }

    #[cfg(windows)]
    #[test]
    fn resolved_local_document_cannot_read_replaced_final_symlink() {
        use std::os::windows::fs::symlink_file;
        let folder = Folder::new();
        let start = explicit(&folder.file("site/index.html", b"index")).unwrap();
        let inside = folder.file("site/content.html", b"inside");
        let outside = folder.file("private.html", b"private");
        let selected = resolve("content.html", &start).unwrap();
        let selected_path = selected.path.as_ref().unwrap();
        assert_eq!(read_limited(selected_path, 64).unwrap(), b"inside");
        fs::remove_file(&inside).unwrap();
        if let Err(error) = symlink_file(&outside, &inside) {
            if error.kind() == std::io::ErrorKind::PermissionDenied
                || error.raw_os_error() == Some(1314) { return; }
            panic!("Cannot create local-document symlink fixture: {error}");
        }
        assert!(read_limited(selected_path, 64).is_err(),
            "a resolved in-root document path read a later out-of-root symlink");
    }

    #[cfg(windows)]
    #[test]
    fn resolved_local_document_cannot_read_replaced_ancestor_directory() {
        use std::os::windows::fs::symlink_dir;
        let folder = Folder::new();
        let start = explicit(&folder.file("site/index.html", b"index")).unwrap();
        let inside = folder.file("site/section/content.html", b"inside");
        let outside = folder.file("private/content.html", b"private");
        let selected = resolve("section/content.html", &start).unwrap();
        assert_eq!(read_limited_location(&selected, 64).unwrap(), b"inside");
        fs::remove_file(&inside).unwrap();
        fs::remove_dir(inside.parent().unwrap()).unwrap();
        if let Err(error) = symlink_dir(outside.parent().unwrap(), inside.parent().unwrap()) {
            if error.kind() == std::io::ErrorKind::PermissionDenied
                || error.raw_os_error() == Some(1314) { return; }
            panic!("Cannot create ancestor-directory symlink fixture: {error}");
        }
        assert!(read_limited_location(&selected, 64).is_err(),
            "a resolved in-root document read a later out-of-root directory symlink");
        assert!(crate::loader::local(&selected).is_err(),
            "the actual document loader read a later out-of-root directory symlink");
    }

    #[cfg(unix)]
    #[test]
    fn document_links_cannot_follow_a_symlink_outside_the_root() {
        let folder = Folder::new();
        let start = explicit(&folder.file("site/index.html", b"index")).unwrap();
        let outside = folder.file("private.html", b"private");
        std::os::unix::fs::symlink(outside, folder.0.join("site/escape.html")).unwrap();
        assert!(resolve("escape.html", &start).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn canonical_drive_prefixes_preserve_unicode_without_accepting_device_names() {
        assert_eq!(
            normalize_canonical(PathBuf::from(r"\\?\C:\測試\😀\page.html")).unwrap(),
            PathBuf::from(r"C:\測試\😀\page.html")
        );
        for invalid in [
            r"\\?\UNC\server\share\page.html",
            r"\\.\C:\page.html",
            r"\\?\C:\folder.\page.html",
            r"\\?\C:\page.html:stream",
            r"\\?\C:\CON.txt",
        ] {
            assert!(
                normalize_canonical(PathBuf::from(invalid)).is_err(),
                "{invalid}"
            );
        }
    }

    #[test]
    fn a_document_keeps_its_source_and_names_files_only_in_its_own_folder() {
        let web = |text: &str| address(text, &Location::home()).unwrap();
        let file = |path: &str, root: &str| Location { path: Some(path.into()), root: Some(root.into()), url: None, fragment: None };
        let page = web("https://example.test/a");
        assert!(page.same_source(&web("https://example.test/b?c#d")));
        for other in ["http://example.test/a", "https://example.test:444/a", "https://www.example.test/a"] { assert!(!page.same_source(&web(other)), "{other}"); }
        let own = file("C:/pages/a.html", "C:/pages");
        assert!(own.same_source(&Location { fragment: Some("part".into()), ..own.clone() }));
        assert!(!own.same_source(&file("C:/pages/b.html", "C:/pages")) && !own.same_source(&file("C:/pages/a.html", "C:/")));
        assert!(!own.same_source(&page) && !page.same_source(&own) && !page.same_source(&Location::home()));

        assert!(page.may_name(&web("http://other.test/")));
        assert!(!page.may_name(&own) && !page.may_name(&Location::home()));
        assert!(own.may_name(&page) && own.may_name(&Location::home()) && own.may_name(&file("C:/pages/b.html", "C:/pages")));
        assert!(!own.may_name(&file("C:/other/b.html", "C:/other")) && !Location::home().may_name(&own));
    }

    #[test]
    fn an_origin_belongs_to_documents_of_its_server_with_and_without_a_sandbox() {
        use crate::url::Origin;
        let web = |text: &str| address(text, &Location::home()).unwrap();
        let page = web("https://example.test/a");
        for (origin, sandboxed) in [(Origin::of(&page), false), (Origin::sandboxed(&page), true)] {
            assert!(origin.may_be_of(&web("https://example.test/b"), sandboxed) && !origin.may_be_of(&page, !sandboxed));
            for other in [web("http://example.test/a"), web("https://other.test/"), Location::home()] { assert!(!origin.may_be_of(&other, sandboxed)); }
        }
        for sandboxed in [false, true] { assert!(Origin::opaque().may_be_of(&Location::home(), sandboxed) && !Origin::opaque().may_be_of(&page, sandboxed)); }
    }
}
