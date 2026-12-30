//! The font catalog of Windows, for reading alone. It knows which file and
//! which font in it belong to an installed family, and gives their bytes.
//! Reading, matching, shaping and drawing a font stay in our own modules, and
//! no path and no name of a file leaves this one.
//! https://learn.microsoft.com/en-us/windows/win32/api/dwrite/
use std::ffi::c_void;
use std::ptr::{null, null_mut, NonNull};

type Raw = *mut c_void;
type Status = i32;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
struct Guid(u32, u16, u16, [u8; 8]);

const FACTORY: Guid = Guid(0xb859ee5a, 0xd838, 0x4b5b, [0xa2, 0xe8, 0x1a, 0xdc, 0x7d, 0x93, 0xdb, 0x48]);
const LOCAL_LOADER: Guid = Guid(0xb2d9f3ec, 0xc9fe, 0x4a11, [0xa2, 0xec, 0xd8, 0x62, 0x08, 0xf7, 0xc0, 0xa2]);
/// The process shares its catalog with other users of it.
const SHARED: i32 = 0;

#[link(name = "dwrite")]
extern "system" {
    fn DWriteCreateFactory(kind: i32, interface: *const Guid, factory: *mut Raw) -> Status;
}
#[link(name = "kernel32")]
extern "system" {
    fn GetSystemWindowsDirectoryW(buffer: *mut u16, size: u32) -> u32;
}

/// The places of all methods in use, in the tables of their interfaces. None of
/// them matches, shapes or draws.
mod method {
    pub(super) const QUERY_INTERFACE: usize = 0;
    pub(super) const RELEASE: usize = 2;
    pub(super) const FACTORY_SYSTEM_COLLECTION: usize = 3;
    pub(super) const COLLECTION_FAMILY: usize = 4;
    pub(super) const COLLECTION_FIND: usize = 5;
    pub(super) const LIST_COUNT: usize = 4;
    pub(super) const LIST_FONT: usize = 5;
    pub(super) const FONT_WEIGHT: usize = 4;
    pub(super) const FONT_STRETCH: usize = 5;
    pub(super) const FONT_STYLE: usize = 6;
    pub(super) const FONT_SIMULATIONS: usize = 10;
    pub(super) const FONT_FACE: usize = 13;
    pub(super) const FACE_TYPE: usize = 3;
    pub(super) const FACE_FILES: usize = 4;
    pub(super) const FACE_INDEX: usize = 5;
    pub(super) const FACE_SIMULATIONS: usize = 6;
    pub(super) const FILE_KEY: usize = 3;
    pub(super) const FILE_LOADER: usize = 4;
    pub(super) const LOADER_STREAM: usize = 3;
    pub(super) const LOCAL_PATH_LENGTH: usize = 4;
    pub(super) const LOCAL_PATH: usize = 5;
    pub(super) const STREAM_READ: usize = 3;
    pub(super) const STREAM_RELEASE: usize = 4;
    pub(super) const STREAM_SIZE: usize = 5;
    pub(super) const STREAM_WRITTEN: usize = 6;
}

/// One reference to an object of the catalog.
struct Object(NonNull<c_void>);

impl Object {
    /// The object that a call hands out, unless the call fails.
    fn made(call: impl FnOnce(*mut Raw) -> Status) -> Option<Self> {
        let mut raw: Raw = null_mut();
        let status = call(&mut raw);
        let object = NonNull::new(raw).map(Self);
        object.filter(|_| status >= 0)
    }

    fn raw(&self) -> Raw { self.0.as_ptr() }

    /// A method by its place in the table of the interface.
    ///
    /// # Safety
    /// The object has the interface that the place belongs to, and `F` is the
    /// type of that method.
    unsafe fn method<F: Copy>(&self, place: usize) -> F {
        const { assert!(size_of::<F>() == size_of::<Raw>()) };
        let table = *self.raw().cast::<*const Raw>();
        std::mem::transmute_copy(&*table.add(place))
    }

    /// A method without input that only returns a number.
    ///
    /// # Safety
    /// As for `method`.
    unsafe fn number(&self, place: usize) -> u32 {
        let own: unsafe extern "system" fn(Raw) -> u32 = self.method(place);
        own(self.raw())
    }
}

impl Drop for Object {
    fn drop(&mut self) {
        // Every object begins with the methods of IUnknown.
        unsafe { self.number(method::RELEASE) };
    }
}

/// What tells the file of a font from others: the reference of Windows, the
/// size, the time of the last change and the place in the file.
#[derive(Clone, PartialEq, Eq)]
struct FileKey { reference: Box<[u8]>, size: u64, written: u64, index: u32 }

crate::wire::wire!(struct FileKey { reference, size, written, index });

impl std::fmt::Debug for FileKey {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { out.write_str("Key") }
}

/// The face and, once its file has been read, the contents of the file.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Key { file: FileKey, digest: Option<[u8; 32]> }

crate::wire::wire!(struct Key { file, digest });

impl std::fmt::Debug for Key {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { out.write_str("Key") }
}

/// The fonts that are installed at one time.
pub(super) struct Catalog { collection: Object, folder: Vec<u16> }

/// A font of the catalog that may be read.
pub(super) struct Listed { stream: Object, key: FileKey }

impl Catalog {
    /// The present catalog. `fresh` looks for fonts that came or went since the
    /// last time.
    pub(super) fn open(fresh: bool) -> Option<Self> {
        let folder = folder()?;
        unsafe {
            let factory = Object::made(|out| DWriteCreateFactory(SHARED, &FACTORY, out))?;
            let own: unsafe extern "system" fn(Raw, *mut Raw, i32) -> Status = factory.method(method::FACTORY_SYSTEM_COLLECTION);
            let collection = Object::made(|out| own(factory.raw(), out, i32::from(fresh)))?;
            Some(Self { collection, folder })
        }
    }

    /// The font of a family with exactly this weight and slant, in the usual
    /// width.
    pub(super) fn find(&self, family: &str, weight: u16, italic: bool) -> Option<Listed> {
        let name: Vec<u16> = family.encode_utf16().chain([0]).collect();
        let (mut at, mut exists) = (0u32, 0i32);
        unsafe {
            let find: unsafe extern "system" fn(Raw, *const u16, *mut u32, *mut i32) -> Status = self.collection.method(method::COLLECTION_FIND);
            if find(self.collection.raw(), name.as_ptr(), &mut at, &mut exists) < 0 || exists == 0 { return None; }
            let own: unsafe extern "system" fn(Raw, u32, *mut Raw) -> Status = self.collection.method(method::COLLECTION_FAMILY);
            let fonts = Object::made(|out| own(self.collection.raw(), at, out))?;
            let own: unsafe extern "system" fn(Raw, u32, *mut Raw) -> Status = fonts.method(method::LIST_FONT);
            (0..fonts.number(method::LIST_COUNT)).find_map(|at| {
                let font = Object::made(|out| own(fonts.raw(), at, out))?;
                admitted(&font, weight, italic, &self.folder)
            })
        }
    }
}

/// The folder of the fonts that belong to Windows. Fonts elsewhere are those of
/// one user or program.
pub(super) fn folder() -> Option<Vec<u16>> {
    let mut buffer = [0u16; 512];
    let length = unsafe { GetSystemWindowsDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    let windows = buffer.get(..length).filter(|name| !name.is_empty())?;
    let end = if windows.ends_with(&[u16::from(b'\\')]) { "Fonts\\" } else { "\\Fonts\\" };
    Some(windows.iter().copied().chain(end.encode_utf16()).collect())
}

/// Whether a file lies in a folder itself.
fn lies_in(path: &[u16], folder: &[u16]) -> bool {
    let small = |text: &[u16]| String::from_utf16(text).ok().map(|text| text.to_lowercase());
    let Some((start, name)) = path.split_at_checked(folder.len()) else { return false };
    !name.is_empty() && !name.iter().any(|&unit| [b'\\', b'/', b':'].map(u16::from).contains(&unit)) && small(start).is_some_and(|start| Some(start) == small(folder))
}

/// A font that is a file of Windows and no imitation of a missing one.
///
/// # Safety
/// The object is a font of the catalog.
unsafe fn admitted(font: &Object, weight: u16, italic: bool, folder: &[u16]) -> Option<Listed> {
    const USUAL_STRETCH: u32 = 5;
    let style = if italic { 2 } else { 0 };
    if [method::FONT_SIMULATIONS, method::FONT_WEIGHT, method::FONT_STRETCH, method::FONT_STYLE].map(|place| font.number(place)) != [0, weight.into(), USUAL_STRETCH, style] { return None; }
    let own: unsafe extern "system" fn(Raw, *mut Raw) -> Status = font.method(method::FONT_FACE);
    let face = Object::made(|out| own(font.raw(), out))?;
    // Outlines of both kinds, alone or in a collection.
    if face.number(method::FACE_TYPE) > 2 || face.number(method::FACE_SIMULATIONS) != 0 { return None; }
    // Old kinds of fonts have several files.
    let own: unsafe extern "system" fn(Raw, *mut u32, *mut Raw) -> Status = face.method(method::FACE_FILES);
    let mut count = 0u32;
    if own(face.raw(), &mut count, null_mut()) < 0 || count != 1 { return None; }
    let file = Object::made(|out| own(face.raw(), &mut count, out))?;
    let own: unsafe extern "system" fn(Raw, *mut Raw) -> Status = file.method(method::FILE_LOADER);
    let loader = Object::made(|out| own(file.raw(), out))?;
    // Only the loader of local files knows this interface.
    let own: unsafe extern "system" fn(Raw, *const Guid, *mut Raw) -> Status = loader.method(method::QUERY_INTERFACE);
    let local = Object::made(|out| own(loader.raw(), &LOCAL_LOADER, out))?;
    let own: unsafe extern "system" fn(Raw, *mut *const c_void, *mut u32) -> Status = file.method(method::FILE_KEY);
    let (mut reference, mut size) = (null(), 0u32);
    if own(file.raw(), &mut reference, &mut size) < 0 || reference.is_null() || !(1..=65_536).contains(&size) { return None; }
    if !lies_in(&path(&local, reference, size)?, folder) { return None; }
    let own: unsafe extern "system" fn(Raw, *const c_void, u32, *mut Raw) -> Status = local.method(method::LOADER_STREAM);
    let stream = Object::made(|out| own(local.raw(), reference, size, out))?;
    // The file still owns its reference here.
    let reference: Box<[u8]> = std::slice::from_raw_parts(reference.cast::<u8>(), size as usize).into();
    let number = |place: usize| {
        let own: unsafe extern "system" fn(Raw, *mut u64) -> Status = stream.method(place);
        let mut value = 0;
        (own(stream.raw(), &mut value) >= 0).then_some(value)
    };
    let key = FileKey { reference, size: number(method::STREAM_SIZE)?, written: number(method::STREAM_WRITTEN)?, index: face.number(method::FACE_INDEX) };
    Some(Listed { stream, key })
}

/// # Safety
/// The object is the loader of local files, and the reference one of its own.
unsafe fn path(local: &Object, reference: *const c_void, size: u32) -> Option<Vec<u16>> {
    let own: unsafe extern "system" fn(Raw, *const c_void, u32, *mut u32) -> Status = local.method(method::LOCAL_PATH_LENGTH);
    let mut length = 0u32;
    if own(local.raw(), reference, size, &mut length) < 0 || length > 32_768 { return None; }
    let mut path = vec![0u16; length as usize + 1];
    let own: unsafe extern "system" fn(Raw, *const c_void, u32, *mut u16, u32) -> Status = local.method(method::LOCAL_PATH);
    if own(local.raw(), reference, size, path.as_mut_ptr(), length + 1) < 0 { return None; }
    path.truncate(length as usize);
    Some(path)
}

impl Listed {
    /// Which font of its file it is.
    pub(super) fn index(&self) -> usize { self.key.index as usize }

    /// Some bytes of the file.
    pub(super) fn part(&self, at: u64, size: usize) -> Option<Vec<u8>> {
        if size == 0 || at.checked_add(size as u64)? > self.key.size { return None; }
        unsafe { Fragment::new(&self.stream, at, size as u64) }.map(|part| part.bytes().to_vec())
    }

    /// What tells a font that nothing has read from others: its file, without
    /// the contents. Reading every installed file for this is most of the
    /// time of a start.
    pub(super) fn unread(&self) -> Key { Key { file: self.key.clone(), digest: None } }

    /// Use the same bytes for the cache key and the font reader.
    pub(super) fn read_keyed(self) -> Option<(Key, Vec<u8>)> {
        let bytes = self.read()?;
        let key = Key { file: self.key, digest: Some(crate::crypto_hash::sha256(&bytes)) };
        Some((key, bytes))
    }

    /// The whole file, as long as it has the size that it had in the catalog.
    pub(super) fn read(&self) -> Option<Vec<u8>> {
        const PART: u64 = 1024 * 1024;
        if self.key.size == 0 || self.key.size > crate::font::MAX_INSTALLED_BYTES as u64 { return None; }
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(self.key.size as usize).ok()?;
        while (bytes.len() as u64) < self.key.size {
            let at = bytes.len() as u64;
            let part = unsafe { Fragment::new(&self.stream, at, PART.min(self.key.size - at)) }?;
            bytes.extend_from_slice(part.bytes());
        }
        Some(bytes)
    }
}

/// A part of a file that the catalog keeps in memory until it is given back.
struct Fragment<'a> { stream: &'a Object, start: *const u8, size: usize, context: Raw }

impl<'a> Fragment<'a> {
    /// # Safety
    /// The object is a stream of a font file.
    unsafe fn new(stream: &'a Object, at: u64, size: u64) -> Option<Self> {
        let own: unsafe extern "system" fn(Raw, *mut *const c_void, u64, u64, *mut Raw) -> Status = stream.method(method::STREAM_READ);
        let (mut start, mut context) = (null(), null_mut());
        // A call that fails gives nothing that could be given back.
        if own(stream.raw(), &mut start, at, size, &mut context) < 0 { return None; }
        let part = Self { stream, start: start.cast(), size: size as usize, context };
        (!part.start.is_null()).then_some(part)
    }

    fn bytes(&self) -> &[u8] { unsafe { std::slice::from_raw_parts(self.start, self.size) } }
}

impl Drop for Fragment<'_> {
    fn drop(&mut self) {
        unsafe {
            let own: unsafe extern "system" fn(Raw, Raw) = self.stream.method(method::STREAM_RELEASE);
            own(self.stream.raw(), self.context);
        }
    }
}

#[cfg(test)]
#[path = "font_catalog_tests.rs"]
mod tests;
