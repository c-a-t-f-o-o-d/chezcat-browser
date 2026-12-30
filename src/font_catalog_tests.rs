//! The font catalog, by the one of this system and by a stand-in that counts
//! its objects.
use super::*;
use std::cell::{Cell, RefCell};

const FOLDER: &str = "C:\\WINDOWS\\Fonts\\";
fn wide(text: &str) -> Vec<u16> { text.encode_utf16().collect() }

/// What a font of the stand-in says.
#[derive(Clone)]
struct Facts {
    simulations: [u32; 2], weight: u32, stretch: u32, style: u32, kind: u32, index: u32, files: u32,
    local: bool, reference: Vec<u8>, path: String, data: Vec<u8>, size: u64,
    /// The part of the file that fails, and whether by a status or without bytes.
    fails: Option<(usize, bool)>,
}

impl Default for Facts {
    fn default() -> Self {
        Self { simulations: [0; 2], weight: 400, stretch: 5, style: 0, kind: 1, index: 0, files: 1, local: true, reference: vec![1, 2, 3], path: format!("{FOLDER}A.TTF"), data: vec![7; 10], size: 10, fails: None }
    }
}

struct World { facts: Facts, objects: Cell<usize>, parts: RefCell<Vec<(u64, u64)>>, held: Cell<usize> }

#[repr(C)]
struct Fake { table: *const Raw, world: *const World }

fn stand_in(facts: Facts) -> Box<World> { Box::new(World { facts, objects: Cell::new(0), parts: RefCell::default(), held: Cell::new(0) }) }
fn made(world: *const World, table: &'static Table) -> Raw {
    unsafe { (*world).objects.set((*world).objects.get() + 1) };
    Box::into_raw(Box::new(Fake { table: table.0.as_ptr(), world })).cast()
}
unsafe fn world<'a>(own: Raw) -> &'a World { &*(*own.cast::<Fake>()).world }

struct Table([Raw; 16]);
unsafe impl Sync for Table {}
const NO: Raw = null_mut();
const fn table(methods: [Raw; 16]) -> Table { Table(methods) }

unsafe extern "system" fn unknown(_: Raw, _: *const Guid, _: *mut Raw) -> Status { panic!("not in use") }
unsafe extern "system" fn release(own: Raw) -> u32 {
    let world = world(own);
    world.objects.set(world.objects.get() - 1);
    drop(Box::from_raw(own.cast::<Fake>()));
    0
}
macro_rules! says { ($name:ident, $world:ident => $value:expr) => { unsafe extern "system" fn $name(own: Raw) -> u32 { let $world = &world(own).facts; $value } } }
says!(weight, facts => facts.weight);
says!(stretch, facts => facts.stretch);
says!(style, facts => facts.style);
says!(font_simulations, facts => facts.simulations[0]);
says!(face_simulations, facts => facts.simulations[1]);
says!(kind, facts => facts.kind);
says!(index, facts => facts.index);
unsafe extern "system" fn face(own: Raw, out: *mut Raw) -> Status { *out = made(world(own), &FACE); 0 }
unsafe extern "system" fn files(own: Raw, count: *mut u32, out: *mut Raw) -> Status {
    *count = world(own).facts.files;
    if !out.is_null() { *out = made(world(own), &FILE); }
    0
}
unsafe extern "system" fn key(own: Raw, out: *mut *const c_void, size: *mut u32) -> Status {
    let reference = &world(own).facts.reference;
    (*out, *size) = (reference.as_ptr().cast(), reference.len() as u32);
    0
}
unsafe extern "system" fn loader(own: Raw, out: *mut Raw) -> Status { *out = made(world(own), &LOADER); 0 }
unsafe extern "system" fn local(own: Raw, interface: *const Guid, out: *mut Raw) -> Status {
    assert_eq!(*interface, LOCAL_LOADER);
    if !world(own).facts.local { return -1; }
    *out = made(world(own), &LOADER);
    0
}
unsafe extern "system" fn stream(own: Raw, _: *const c_void, size: u32, out: *mut Raw) -> Status {
    assert_eq!(size as usize, world(own).facts.reference.len());
    *out = made(world(own), &STREAM);
    0
}
unsafe extern "system" fn path_length(own: Raw, _: *const c_void, _: u32, out: *mut u32) -> Status { *out = wide(&world(own).facts.path).len() as u32; 0 }
unsafe extern "system" fn whole_path(own: Raw, _: *const c_void, _: u32, out: *mut u16, room: u32) -> Status {
    let path: Vec<u16> = wide(&world(own).facts.path).into_iter().chain([0]).collect();
    assert_eq!(path.len(), room as usize);
    std::ptr::copy_nonoverlapping(path.as_ptr(), out, path.len());
    0
}
unsafe extern "system" fn read(own: Raw, start: *mut *const c_void, at: u64, size: u64, context: *mut Raw) -> Status {
    let world = world(own);
    world.parts.borrow_mut().push((at, size));
    let fails = world.facts.fails.filter(|fails| fails.0 + 1 == world.parts.borrow().len());
    if fails.is_some_and(|fails| fails.1) { return -1; }
    world.held.set(world.held.get() + 1);
    *context = 5 as Raw;
    *start = if fails.is_some() { null() } else { world.facts.data[at as usize..][..size as usize].as_ptr().cast() };
    0
}
unsafe extern "system" fn give_back(own: Raw, context: Raw) {
    assert_eq!(context, 5 as Raw);
    let world = world(own);
    world.held.set(world.held.get() - 1);
}
unsafe extern "system" fn size(own: Raw, out: *mut u64) -> Status { *out = world(own).facts.size; 0 }
unsafe extern "system" fn written(_: Raw, out: *mut u64) -> Status { *out = 99; 0 }

static FONT: Table = table([unknown as Raw, NO, release as Raw, NO, weight as Raw, stretch as Raw, style as Raw, NO, NO, NO, font_simulations as Raw, NO, NO, face as Raw, NO, NO]);
static FACE: Table = table([unknown as Raw, NO, release as Raw, kind as Raw, files as Raw, index as Raw, face_simulations as Raw, NO, NO, NO, NO, NO, NO, NO, NO, NO]);
static FILE: Table = table([unknown as Raw, NO, release as Raw, key as Raw, loader as Raw, NO, NO, NO, NO, NO, NO, NO, NO, NO, NO, NO]);
static LOADER: Table = table([local as Raw, NO, release as Raw, stream as Raw, path_length as Raw, whole_path as Raw, NO, NO, NO, NO, NO, NO, NO, NO, NO, NO]);
static STREAM: Table = table([unknown as Raw, NO, release as Raw, read as Raw, give_back as Raw, size as Raw, written as Raw, NO, NO, NO, NO, NO, NO, NO, NO, NO]);

/// Ask for a font of the stand-in, and check that nothing of it is left.
fn with<T>(facts: Facts, wanted: (u16, bool), then: impl FnOnce(Option<Listed>, &World) -> T) -> T {
    let world = stand_in(facts);
    let font = Object(NonNull::new(made(&*world, &FONT)).unwrap());
    let listed = unsafe { admitted(&font, wanted.0, wanted.1, &wide(FOLDER)) };
    drop(font);
    let out = then(listed, &world);
    assert_eq!((world.objects.get(), world.held.get()), (0, 0));
    out
}
fn admits(change: impl FnOnce(&mut Facts)) -> bool {
    let mut facts = Facts::default();
    change(&mut facts);
    with(facts, (400, false), |listed, _| listed.is_some())
}

#[test]
fn only_a_real_font_in_a_file_of_the_system_is_admitted() {
    assert!(admits(|_| {}));
    assert!(admits(|facts| facts.kind = 0) && admits(|facts| (facts.kind, facts.index) = (2, 3)));
    // Imitated weights and slants, by the font or its face.
    for simulations in [[1, 0], [2, 0], [0, 1], [0, 3]] { assert!(!admits(|facts| facts.simulations = simulations), "{simulations:?}"); }
    // Fonts of several files, and old or unknown kinds.
    for files in [0, 2, 3] { assert!(!admits(|facts| facts.files = files), "{files}"); }
    for kind in 3..9 { assert!(!admits(|facts| facts.kind = kind), "{kind}"); }
    // A font that a program made up, or from a server.
    assert!(!admits(|facts| facts.local = false));
    assert!(!admits(|facts| facts.reference.clear()));
    // Files of a user or program, and names that only look like the folder.
    assert!(admits(|facts| facts.path = "c:\\Windows\\FONTS\\a.ttf".into()));
    for path in ["C:\\Users\\A\\AppData\\Local\\Microsoft\\Windows\\Fonts\\A.TTF", "C:\\WINDOWS\\Fonts\\more\\A.TTF", "C:\\WINDOWS\\Fonts\\..\\A.TTF", "C:\\WINDOWS\\Fonts/../A.TTF",
        "C:\\WINDOWS\\Fonts\\A.TTF:x", "C:\\WINDOWS\\Fonts\\", "C:\\WINDOWS\\FontsA\\A.TTF", "A.TTF", ""] {
        assert!(!admits(|facts| facts.path = path.into()), "{path}");
    }
}

#[test]
fn a_font_has_exactly_the_weight_slant_and_width() {
    let is = |facts: Facts, wanted| with(facts, wanted, |listed, _| listed.is_some());
    let font = |weight, style, stretch| Facts { weight, style, stretch, ..Facts::default() };
    for (weight, italic) in [(400, false), (400, true), (700, false), (700, true)] {
        for own in [400, 600, 700] { for style in 0..3 { for stretch in [3, 5] {
            assert_eq!(is(font(own, style, stretch), (weight, italic)), own == u32::from(weight) && style == if italic { 2 } else { 0 } && stretch == 5, "{own} {style} {stretch}");
        } } }
    }
}

#[test]
fn files_are_read_in_parts_that_are_given_back() {
    const PART: usize = 1024 * 1024;
    let data: Vec<u8> = (0..2 * PART + 10).map(|at| (at % 251) as u8).collect();
    let facts = |fails| Facts { size: data.len() as u64, data: data.clone(), index: 4, fails, ..Facts::default() };
    let parts = [(0, PART as u64), (PART as u64, PART as u64), (2 * PART as u64, 10)];
    with(facts(None), (400, false), |listed, world| {
        let listed = listed.unwrap();
        assert!(listed.read().as_deref() == Some(&data) && listed.index() == 4);
        assert_eq!(*world.parts.borrow(), parts);
    });
    for (at, status) in [(0, true), (1, true), (2, true), (0, false), (1, false), (2, false)] {
        with(facts(Some((at, status))), (400, false), |listed, world| {
            assert!(listed.unwrap().read().is_none(), "{at} {status}");
            assert_eq!(*world.parts.borrow(), parts[..=at]);
            assert_eq!(world.held.get(), 0);
        });
    }
    // The size is known before the first part.
    for size in [0, 32 * PART as u64 + 1, u64::MAX] {
        with(Facts { size, ..Facts::default() }, (400, false), |listed, world| assert!(listed.unwrap().read().is_none() && world.parts.borrow().is_empty(), "{size}"));
    }
}

#[test]
fn a_part_of_a_file_is_read_alone_and_given_back() {
    let facts = |fails| Facts { size: 10, data: (0..10).collect(), fails, ..Facts::default() };
    with(facts(None), (400, false), |listed, world| {
        let listed = listed.unwrap();
        assert_eq!([(0, 4), (7, 3)].map(|(at, size)| listed.part(at, size)), [Some(vec![0, 1, 2, 3]), Some(vec![7, 8, 9])]);
        // Nothing is asked for outside of the file.
        assert_eq!([(0, 0), (7, 4), (10, 1), (u64::MAX, 1)].map(|(at, size)| listed.part(at, size)), [const { None }; 4]);
        assert_eq!((world.parts.borrow().as_slice(), world.held.get()), (&[(0, 4), (7, 3)][..], 0));
    });
    for status in [true, false] { with(facts(Some((0, status))), (400, false), |listed, _| assert_eq!(listed.unwrap().part(0, 4), None)); }
}

#[test]
fn a_key_tells_files_apart_and_says_nothing_about_them() {
    let key = |change: fn(&mut Facts)| {
        let mut facts = Facts::default();
        change(&mut facts);
        with(facts, (400, false), |listed, _| listed.unwrap().key.clone())
    };
    let usual = key(|_| {});
    assert!(usual == key(|_| {}));
    for other in [key(|facts| facts.index = 1), key(|facts| facts.size = 11), key(|facts| facts.reference = vec![1, 2])] { assert!(other != usual); }
    assert_eq!(format!("{usual:?}"), "Key");
}

#[test]
fn same_file_metadata_and_face_index_still_distinguish_different_bytes() {
    let key = |data| with(Facts { data, ..Facts::default() }, (400, false), |listed, _| listed.unwrap().read_keyed().unwrap().0);
    let original = key(vec![7; 10]);
    assert_eq!(original, key(vec![7; 10]));
    let mut changed = vec![7; 10];
    changed[9] = 8;
    assert_ne!(original, key(changed));
    assert_eq!(format!("{original:?}"), "Key");
}

#[test]
fn the_catalog_of_this_system_names_its_own_files() {
    let catalog = Catalog::open(false).unwrap();
    let folder = String::from_utf16(&folder().unwrap()).unwrap();
    for (family, weight, italic, file) in [("Arial", 400, false, "arial.ttf"), ("arial", 700, true, "arialbi.ttf"), ("Segoe UI", 700, false, "segoeuib.ttf"), ("Cambria Math", 400, false, "cambria.ttc")] {
        let listed = catalog.find(family, weight, italic).unwrap();
        let bytes = listed.read().unwrap();
        assert!(bytes == std::fs::read(format!("{folder}{file}")).unwrap(), "{family}");
        assert!(crate::font::Font::parse_index(&bytes, listed.index()).is_ok(), "{family}");
        assert_eq!(listed.index() != 0, family == "Cambria Math");
    }
    assert!(catalog.find("No such family", 400, false).is_none() && catalog.find("", 400, false).is_none());
    // The width of this font is another one, and that family has no slanted one.
    assert!(catalog.find("Arial Narrow", 400, false).is_none() && catalog.find("Tahoma", 400, true).is_none());
}

/// Windows lists fonts here and does nothing else with them.
#[test]
fn no_other_part_of_the_browser_uses_the_font_service() {
    let mut files = 0;
    for entry in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src")).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if !name.ends_with(".rs") || name.starts_with("font_catalog") { continue; }
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!["DWrite", "DirectWrite", "\"dwrite"].iter().any(|word| text.contains(word)), "{name}");
        files += 1;
    }
    assert!(files > 500);
    // The interfaces for matching, shaping, layout and pictures are not here.
    let own = include_str!("font_catalog.rs");
    let methods = own.split("mod method {").nth(1).unwrap().split("\n}").next().unwrap();
    let count = methods.lines().filter(|line| line.contains("pub(super) const")).count();
    assert_eq!((count, own.matches("fn DWrite").count(), own.matches("Guid(0x").count()), (25, 1, 2));
}

#[test]
fn a_font_that_nothing_has_read_is_told_apart_by_its_file_alone() {
    let unread = |facts| with(facts, (400, false), |listed, _| listed.unwrap().unread());
    let plain = unread(Facts::default());
    // No part of the file is read for it: a file that cannot be read has the same identity.
    assert_eq!(plain, unread(Facts { fails: Some((0, true)), ..Facts::default() }));
    assert!(with(Facts { fails: Some((0, true)), ..Facts::default() }, (400, false), |listed, _| listed.unwrap().read_keyed().is_none()));
    assert_eq!(plain, unread(Facts { data: vec![8; 10], ..Facts::default() }));
    // Another file is another font, and a font that was read is told by its contents too.
    assert_ne!(plain, unread(Facts { reference: vec![9], ..Facts::default() }));
    assert_ne!(plain, with(Facts::default(), (400, false), |listed, _| listed.unwrap().read_keyed().unwrap().0));
}
