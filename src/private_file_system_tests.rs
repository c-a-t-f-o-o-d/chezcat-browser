use super::*;
use io::{Command, Context, Data, SyncAccess, Transfer};
use Kind::{Directory, File};

fn limits() -> Limits {
    Limits {
        partitions: 4, key_bytes: 128, entries: 4096, depth: 1024, name_bytes: 128,
        path_bytes: 4096, file_bytes: 65536, quota: 81920, open_files: 12,
        staged_bytes: 131072, seen_names: 5000,
    }
}

fn work() -> Work<'static> { Work::new(1 << 26, &|| false, &|_| Permission::Granted, 123) }

fn storage() -> Storage { Storage::new(limits()) }

fn bucket(s: &mut Storage) -> &mut Bucket {
    s.bucket(Some(b"first"), "https://example.org", &mut work()).unwrap()
}

fn file(b: &mut Bucket, name: &str) -> Handle {
    b.child(&b.root(), name, File, true, &mut work()).unwrap()
}

fn sync(b: &Bucket, h: &Handle) -> SyncAccess {
    b.sync_access(h, Context::DedicatedWorker, &mut work()).unwrap()
}

fn fill(b: &mut Bucket, h: &Handle, data: &[u8]) {
    let mut access = sync(b, h);
    b.write_sync(&mut access, data, None, &mut work()).unwrap();
}

fn bytes(b: &Bucket, h: &Handle) -> Vec<u8> { b.snapshot(h, &mut work()).unwrap().bytes }

#[test]
fn bucket_identity_and_transfer() {
    let s = &mut storage();
    let w = &mut work();
    assert_eq!(s.bucket(None, "https://example.org", w).err(), Some(Error::Security));
    let b = bucket(s);
    let root = b.root();
    assert_eq!(root.name(), "");
    assert_eq!(root.kind(), Directory);
    let h = file(b, "a");
    fill(b, &h, b"one");
    let saved = b.serialize(&h, w).unwrap();
    let b = bucket(s);
    assert!(root.same_entry(&b.root()));
    let second = b.deserialize(&saved, w).unwrap();
    assert!(h.same_entry(&second));
    assert_eq!(bytes(b, &second), b"one");
    assert_eq!(s.bucket(Some(b"first"), "https://example.com", w).err(), Some(Error::Security));
    for (key, origin) in [("second", "https://example.org"), ("third", "https://example.com")] {
        let other = s.bucket(Some(key.as_bytes()), origin, w).unwrap();
        let isolated = file(other, "a");
        assert!(!h.same_entry(&isolated));
        assert_eq!(root.resolve(&isolated, w), Ok(None));
        assert_eq!(other.deserialize(&saved, w).err(), Some(Error::DataClone));
        assert_eq!(other.snapshot(&h, w), Err(Error::Security));
        assert_eq!(other.move_entry(&h, &other.root(), "x", w).err(), Some(Error::Security));
        assert_eq!(other.move_entry(&isolated, &root, "x", w).err(), Some(Error::Security));
        assert!(bytes(other, &isolated).is_empty());
    }
}

#[test]
fn standard_locator_and_component_resolution() {
    let s = &mut storage();
    let b = bucket(s);
    let w = &mut work();
    let root = b.root();
    let data = b.child(&root, "data", Directory, true, w).unwrap();
    let drafts = b.child(&data, "drafts", Directory, true, w).unwrap();
    let example = b.child(&drafts, "example.txt", File, true, w).unwrap();
    assert_eq!(root.resolve(&example, w).unwrap().unwrap(), ["data", "drafts", "example.txt"]);
    assert_eq!(data.resolve(&example, w).unwrap().unwrap(), ["drafts", "example.txt"]);
    assert_eq!(drafts.resolve(&drafts, w), Ok(Some(vec![])));
    assert_eq!(drafts.resolve(&data, w), Ok(None));
    let elsewhere = b.child(&root, "database", Directory, true, w).unwrap();
    assert_eq!(data.resolve(&elsewhere, w), Ok(None));
    assert_eq!(b.remove(&root, "data", false, w), Err(Error::InvalidModification));
    b.remove(&root, "data", true, w).unwrap();
    assert_eq!(b.remove(&root, "data", true, w), Err(Error::NotFound));
    assert_eq!(example.name(), "example.txt");
    assert_eq!(example.kind(), File);
    assert_eq!(b.snapshot(&example, w), Err(Error::NotFound));
    assert_eq!(data.resolve(&example, w).unwrap().unwrap(), ["drafts", "example.txt"]);
}

#[test]
fn name_and_lookup_precedence() {
    let s = &mut storage();
    let b = bucket(s);
    let root = b.root();
    let w = &mut work();
    let d = b.child(&root, "folder", Directory, true, w).unwrap();
    let f = file(b, "item");
    for bad in ["", ".", "..", "a/b", "../x", r"..\x", "C:foo", "x\0y", r"\\host\share"] {
        assert_eq!(b.child(&root, bad, File, true, w).err(), Some(Error::Type));
        assert_eq!(b.remove(&root, bad, true, w), Err(Error::Type));
        assert_eq!(b.move_entry(&f, &root, bad, w).err(), Some(Error::Type));
    }
    assert_eq!(b.child(&root, "missing", File, false, w).err(), Some(Error::NotFound));
    assert_eq!(b.child(&root, "folder", File, true, w).err(), Some(Error::TypeMismatch));
    assert_eq!(b.child(&root, "item", Directory, false, w).err(), Some(Error::TypeMismatch));
    assert!(d.same_entry(&b.child(&root, "folder", Directory, false, w).unwrap()));
    assert!(f.same_entry(&b.child(&root, "item", File, false, w).unwrap()));
    let literal = b.child(&root, "%2e%2e%2f", File, true, w).unwrap();
    assert_eq!(literal.name(), "%2e%2e%2f");
}

#[test]
fn missing_entries_do_not_request_permission() {
    let s = &mut storage();
    let b = bucket(s);
    let root = b.root();
    let w = &mut work();
    let d = b.child(&root, "d", Directory, true, w).unwrap();
    let f = b.child(&d, "f", File, true, w).unwrap();
    let mut iter = b.iterate(&d, w).unwrap();
    b.remove(&root, "d", true, w).unwrap();
    let w = &mut Work::new(10000, &|| false, &|_| panic!("unexpected permission call"), 0);
    assert_eq!(b.child(&d, "..", File, true, w).err(), Some(Error::Type));
    for kind in [File, Directory] {
        assert_eq!(b.child(&d, "f", kind, false, w).err(), Some(Error::NotFound));
    }
    assert_eq!(b.remove(&d, "f", false, w), Err(Error::NotFound));
    assert_eq!(b.next_child(&mut iter, w).err(), Some(Error::NotFound));
    assert_eq!(b.snapshot(&f, w), Err(Error::NotFound));
    assert_eq!(b.writable(&f, false, w).err(), Some(Error::NotFound));
    assert_eq!(b.sync_access(&f, Context::DedicatedWorker, w).err(), Some(Error::NotFound));
}

#[test]
fn permissions_and_creation_modes() {
    let s = &mut storage();
    let b = bucket(s);
    let root = b.root();
    let mode = Cell::new(None);
    let check = |m| { mode.set(Some(m)); Permission::Granted };
    let w = &mut Work::new(10000, &|| false, &check, 456);
    let h = b.child(&root, "a", File, true, w).unwrap();
    assert_eq!(mode.get(), Some(Access::RequestReadWrite));
    b.child(&root, "a", File, false, w).unwrap();
    assert_eq!(mode.get(), Some(Access::QueryRead));
    b.child(&root, "a", File, true, w).unwrap();
    assert_eq!(mode.get(), Some(Access::RequestReadWrite));
    assert_eq!(b.snapshot(&h, w).unwrap().modified_ms, 456);
    assert_eq!(mode.get(), Some(Access::QueryRead));
    for (permission, error) in [
        (Permission::Denied(None), Error::NotAllowed),
        (Permission::Denied(Some(Error::Security)), Error::Security),
        (Permission::Failed, Error::Unknown),
    ] {
        let check = |_| permission;
        let denied = &mut Work::new(10000, &|| false, &check, 0);
        assert_eq!(b.snapshot(&h, denied), Err(error));
        assert_eq!(b.writable(&h, true, denied).err(), Some(error));
        assert_eq!(b.remove(&root, "a", false, denied), Err(error));
    }
}

#[test]
fn live_iteration_never_repeats_names() {
    let s = &mut storage();
    let b = bucket(s);
    let w = &mut work();
    let root = b.root();
    file(b, "first");
    let mut iter = b.iterate(&root, w).unwrap();
    let first = b.next_child(&mut iter, w).unwrap().unwrap();
    assert_eq!(first.kind(), File);
    b.remove(&root, first.name(), false, w).unwrap();
    let replacement = b.child(&root, "first", Directory, true, w).unwrap();
    assert!(!replacement.same_entry(&first));
    let second = b.child(&root, "next", Directory, true, w).unwrap();
    assert!(b.next_child(&mut iter, w).unwrap().unwrap().same_entry(&second));
    assert!(b.next_child(&mut iter, w).unwrap().is_none());
    file(b, "later");
    assert!(b.next_child(&mut iter, w).unwrap().is_none());
}

#[test]
fn move_rename_and_cycle_refusal() {
    let s = &mut storage();
    let b = bucket(s);
    let w = &mut work();
    let root = b.root();
    let a = b.child(&root, "a", Directory, true, w).unwrap();
    let child = b.child(&a, "nested", Directory, true, w).unwrap();
    let f = b.child(&child, "file", File, true, w).unwrap();
    fill(b, &f, b"bytes");
    let target = b.child(&root, "b", Directory, true, w).unwrap();
    for (src, dest, name) in [(&root, &target, "x"), (&a, &child, "cycle"), (&a, &root, "b")] {
        assert_eq!(b.move_entry(src, dest, name, w).err(), Some(Error::InvalidModification));
    }
    let moved = b.move_entry(&child, &target, "moved", w).unwrap();
    assert_eq!(b.snapshot(&f, w), Err(Error::NotFound));
    let current = b.child(&moved, "file", File, false, w).unwrap();
    let renamed = b.move_entry(&current, &moved, "renamed", w).unwrap();
    assert_eq!(bytes(b, &renamed), b"bytes");
    assert_eq!(b.usage(), 5);
    let lease = sync(b, &renamed);
    assert_eq!(b.remove(&root, "b", true, w), Err(Error::NoModificationAllowed));
    assert_eq!(b.move_entry(&target, &a, "x", w).err(), Some(Error::NoModificationAllowed));
    drop(lease);
    b.remove(&root, "b", true, w).unwrap();
    assert_eq!(b.usage(), 0);
}

#[test]
fn flat_subtrees_and_cancelled_removal() {
    let s = &mut storage();
    let b = bucket(s);
    let w = &mut work();
    let root = b.root();
    let mut deep = root.clone();
    for _ in 0..1023 { deep = b.child(&deep, "x", Directory, true, w).unwrap(); }
    let f = b.child(&deep, "f", File, true, w).unwrap();
    assert_eq!(b.child(&deep, "dir", Directory, true, w).unwrap().kind(), Directory);
    let target = b.child(&root, "target", Directory, true, w).unwrap();
    let x = b.child(&root, "x", Directory, false, w).unwrap();
    assert_eq!(b.move_entry(&x, &target, "x", w).err(), Some(Error::Limit));
    let steps = Cell::new(0);
    let stop = || { steps.set(steps.get() + 1); steps.get() > 50 };
    let stopped = &mut Work::new(10000, &stop, &|_| Permission::Granted, 0);
    assert_eq!(b.remove(&root, "x", true, stopped), Err(Error::Cancelled));
    assert_eq!(bytes(b, &f), b"");
    b.remove(&root, "x", true, w).unwrap();
    assert_eq!(b.snapshot(&f, w), Err(Error::NotFound));
}

#[test]
fn shared_and_exclusive_lock_transitions() {
    let s = &mut storage();
    let b = bucket(s);
    let w = &mut work();
    let f = file(b, "one");
    let other = file(b, "two");
    let alias = b.child(&b.root(), "one", File, false, w).unwrap();
    let mut first = b.writable(&f, false, w).unwrap();
    let mut second = b.writable(&alias, true, w).unwrap();
    assert_eq!(b.sync_access(&f, Context::DedicatedWorker, w).err(), Some(Error::NoModificationAllowed));
    let independent = sync(b, &other);
    assert_eq!(b.size(&independent), Ok(0));
    first.abort();
    first.abort();
    assert_eq!(b.sync_access(&f, Context::DedicatedWorker, w).err(), Some(Error::NoModificationAllowed));
    b.close(&mut second, |_| Ok(true), w).unwrap();
    let mut exclusive = sync(b, &f);
    assert_eq!(b.writable(&alias, false, w).err(), Some(Error::NoModificationAllowed));
    assert_eq!(b.sync_access(&alias, Context::DedicatedWorker, w).err(), Some(Error::NoModificationAllowed));
    exclusive.close();
    let writer = b.writable(&f, true, w).unwrap();
    exclusive.close();
    assert_eq!(b.sync_access(&f, Context::DedicatedWorker, w).err(), Some(Error::NoModificationAllowed));
    drop(writer);
    assert_eq!(b.size(&sync(b, &alias)), Ok(0));
    assert_eq!(b.sync_access(&alias, Context::Other, w).err(), Some(Error::InvalidState));
}

#[test]
fn staged_bytes_snapshots_and_abort() {
    let s = &mut storage();
    let b = bucket(s);
    let w = &mut work();
    let f = file(b, "data");
    fill(b, &f, b"abcdef");
    let old = b.snapshot(&f, w).unwrap();
    let mut writer = b.writable(&f, true, w).unwrap();
    assert_eq!(writer.position(), Ok(0));
    b.write(&mut writer, Data::Text("é"), Some(1), w).unwrap();
    assert_eq!(writer.position(), Ok(3));
    assert_eq!(bytes(b, &f), b"abcdef");
    assert_eq!(b.staged(), 6);
    w.modified_ms = 456;
    b.close(&mut writer, |data| Ok(data == b"a\xc3\xa9def"), w).unwrap();
    assert_eq!(bytes(b, &f), b"a\xc3\xa9def");
    assert_eq!(old.bytes, b"abcdef");
    assert_eq!(old.name, "data");
    assert_eq!(old.modified_ms, 123);
    assert_eq!(b.snapshot(&f, w).unwrap().modified_ms, 456);
    assert_eq!(b.staged(), 0);
    assert_eq!(b.seek(&mut writer, 0, w), Err(Error::InvalidState));
    let mut empty = b.writable(&f, false, w).unwrap();
    assert_eq!(b.staged(), 0);
    b.write(&mut empty, Data::Bytes(b"x"), None, w).unwrap();
    empty.abort();
    assert_eq!(bytes(b, &f), b"a\xc3\xa9def");
    let mut empty = b.writable(&f, false, w).unwrap();
    b.close(&mut empty, |_| Ok(true), w).unwrap();
    assert_eq!(b.usage(), 0);
}

#[test]
fn writer_commands_use_byte_positions() {
    let s = &mut storage();
    let b = bucket(s);
    let w = &mut work();
    let f = file(b, "x");
    let mut stream = b.writable(&f, false, w).unwrap();
    let backing = [0xaa, 0x11, 0x22, 0xbb];
    b.write(&mut stream, Data::Bytes(&backing[1..3]), None, w).unwrap();
    b.command(&mut stream, Command::Seek(Some(5)), w).unwrap();
    assert_eq!(b.staged(), 2);
    b.write(&mut stream, Data::Blob(Ok(b"abc")), None, w).unwrap();
    b.truncate(&mut stream, 7, w).unwrap();
    assert_eq!(stream.position(), Ok(7));
    b.truncate(&mut stream, 9, w).unwrap();
    assert_eq!(stream.position(), Ok(7));
    b.seek(&mut stream, 2, w).unwrap();
    b.write(&mut stream, Data::Text("!"), None, w).unwrap();
    assert_eq!(b.usage(), 0);
    b.close(&mut stream, |_| Ok(true), w).unwrap();
    assert_eq!(bytes(b, &f), [17, 34, 33, 0, 0, 97, 98, 0, 0]);
}

#[test]
fn ordinary_write_errors_preserve_lock_and_buffer() {
    let s = &mut storage();
    let b = bucket(s);
    let w = &mut work();
    let f = file(b, "x");
    let mut stream = b.writable(&f, false, w).unwrap();
    b.write(&mut stream, Data::Text("abc"), None, w).unwrap();
    let deny = |mode| {
        assert_eq!(mode, Access::QueryReadWrite);
        Permission::Denied(None)
    };
    let denied = &mut Work::new(100, &|| false, &deny, 0);
    assert_eq!(b.write(&mut stream, Data::Null, None, denied), Err(Error::NotAllowed));
    for op in [Command::Write { data: None, position: None },
        Command::Write { data: Some(Data::Null), position: Some(9) },
        Command::Seek(None), Command::Truncate(None)] {
        assert_eq!(b.command(&mut stream, op, w), Err(Error::Type));
    }
    assert_eq!(b.write(&mut stream, Data::Blob(Err(Error::NotReadable)), Some(0), w),
        Err(Error::NotReadable));
    assert_eq!(stream.position(), Ok(3));
    assert_eq!(b.sync_access(&f, Context::DedicatedWorker, w).err(), Some(Error::NoModificationAllowed));
    b.close(&mut stream, |_| Ok(true), w).unwrap();
    assert_eq!(bytes(b, &f), b"abc");
}

#[test]
fn closing_failures_always_release_just_one_lock() {
    let s = &mut storage();
    let b = bucket(s);
    let f = file(b, "original");
    fill(b, &f, b"old");
    let w = &mut work();
    for error in [Error::NotAllowed, Error::Security, Error::Abort, Error::Unknown, Error::Cancelled] {
        let mut writing = b.writable(&f, false, w).unwrap();
        let mut held = b.writable(&f, true, w).unwrap();
        b.write(&mut writing, Data::Text("new"), None, w).unwrap();
        let stop = || error == Error::Cancelled;
        let permission = |_| match error {
            Error::NotAllowed => Permission::Denied(None),
            Error::Security => Permission::Denied(Some(Error::Security)),
            _ => Permission::Granted,
        };
        let approve = |_: &[u8]| if error == Error::Unknown { Err(error) } else { Ok(false) };
        let mut closing = Work::new(100, &stop, &permission, 0);
        assert_eq!(b.close(&mut writing, approve, &mut closing), Err(error));
        assert_eq!(b.close(&mut writing, |_| Ok(true), w), Err(Error::InvalidState));
        writing.abort();
        assert_eq!(bytes(b, &f), b"old");
        assert_eq!(b.staged(), 3);
        assert_eq!(b.sync_access(&f, Context::DedicatedWorker, w).err(), Some(Error::NoModificationAllowed));
        held.abort();
        assert_eq!(b.size(&sync(b, &f)), Ok(3));
    }
}

#[test]
fn quotas_rechecked_on_close_and_failed_growth() {
    let s = &mut Storage::new(Limits { quota: 6, staged_bytes: 8, ..limits() });
    let b = bucket(s);
    let f = file(b, "first");
    let g = file(b, "second");
    let w = &mut work();
    fill(b, &f, b"ab");
    let mut first = b.writable(&f, true, w).unwrap();
    b.seek(&mut first, 6, w).unwrap();
    assert_eq!(b.write(&mut first, Data::Bytes(b"x"), None, w), Err(Error::QuotaExceeded));
    assert_eq!(b.truncate(&mut first, 7, w), Err(Error::QuotaExceeded));
    assert_eq!(b.staged(), 2);
    assert_eq!(first.position(), Ok(6));
    b.truncate(&mut first, 6, w).unwrap();
    let mut second = b.writable(&g, false, w).unwrap();
    assert_eq!(b.truncate(&mut second, 3, w), Err(Error::Limit));
    second.abort();
    fill(b, &g, b"xy");
    assert_eq!(b.close(&mut first, |_| Ok(true), w), Err(Error::QuotaExceeded));
    assert_eq!(b.staged(), 0);
    assert_eq!(bytes(b, &f), b"ab");
    let mut access = sync(b, &f);
    assert_eq!(b.truncate_sync(&mut access, 5, w), Err(Error::QuotaExceeded));
    assert_eq!(b.write_sync(&mut access, b"12345", None, w), Err(Error::QuotaExceeded));
    assert_eq!(access.position(), Ok(0));
    assert_eq!(b.usage(), 4);
}

#[test]
fn sync_read_prefixes_and_half_open_bounds() {
    let s = &mut storage();
    let b = bucket(s);
    let w = &mut work();
    let f = file(b, "file");
    fill(b, &f, b"abcdef");
    let mut access = sync(b, &f);
    let mut dest = [0xaa; 7];
    assert_eq!(b.read(&mut access, &mut dest[1..4], Some(1), w), Ok(3));
    assert_eq!(&dest, b"\xaabcd\xaa\xaa\xaa");
    assert_eq!(b.read(&mut access, &mut dest[2..6], None, w), Ok(2));
    assert_eq!(&dest, b"\xaabef\xaa\xaa\xaa");
    assert_eq!(b.read(&mut access, &mut dest, None, w), Ok(0));
    assert_eq!(b.read(&mut access, &mut dest, Some(20), w), Ok(0));
    assert_eq!(access.position(), Ok(6));
    assert_eq!(b.read(&mut access, &mut [], Some(u64::MAX), w), Err(Error::Type));
    assert_eq!(b.read(&mut access, &mut [], Some(3), w), Ok(0));
    assert_eq!(access.position(), Ok(3));
    dest.fill(0xaa);
    assert_eq!(b.read_transfer(&mut access, &mut dest[2..6], Some(2), Transfer::KnownPrefix(1), w), Ok(1));
    assert_eq!(dest, [170, 170, 99, 170, 170, 170, 170]);
    for transfer in [Transfer::Unknown, Transfer::KnownPrefix(3)] {
        assert_eq!(b.read_transfer(&mut access, &mut dest, Some(4), transfer, w), Ok(0));
        assert_eq!(access.position(), Ok(4));
        assert_eq!(dest, [170, 170, 99, 170, 170, 170, 170]);
    }
}

#[test]
fn sync_write_truncate_and_close() {
    let s = &mut storage();
    let b = bucket(s);
    let w = &mut work();
    let f = file(b, "file");
    let mut a = sync(b, &f);
    assert_eq!(b.write_sync(&mut a, b"abcd", None, w), Ok(4));
    assert_eq!(b.write_transfer(&mut a, b"XYZ", Some(1), Transfer::KnownPrefix(1), w), Ok(1));
    assert_eq!(a.position(), Ok(2));
    assert_eq!(b.write_transfer(&mut a, b"?", None, Transfer::Unknown, w), Err(Error::InvalidState));
    assert_eq!(bytes(b, &f), b"aXcd");
    assert_eq!(b.write_sync(&mut a, b"!", Some(6), w), Ok(1));
    assert_eq!(bytes(b, &f), b"aXcd\0\0!");
    b.truncate_sync(&mut a, 3, w).unwrap();
    assert_eq!(a.position(), Ok(3));
    b.truncate_sync(&mut a, 5, w).unwrap();
    assert_eq!(b.size(&a), Ok(5));
    assert_eq!(bytes(b, &f), b"aXc\0\0");
    assert_eq!(a.position(), Ok(3));
    assert_eq!(b.truncate_sync(&mut a, u64::MAX, w), Err(Error::Type));
    assert_eq!(b.write_sync(&mut a, &[], Some(u64::MAX), w), Err(Error::Type));
    b.flush(&a).unwrap();
    a.close();
    a.close();
    assert_eq!(b.read(&mut a, &mut [], None, w), Err(Error::InvalidState));
    assert_eq!(b.write_sync(&mut a, b"", None, w), Err(Error::InvalidState));
    assert_eq!(b.size(&a), Err(Error::InvalidState));
    assert_eq!(b.flush(&a), Err(Error::InvalidState));
    assert_eq!(b.truncate_sync(&mut a, 0, w), Err(Error::InvalidState));
}

#[test]
fn limits_and_interrupted_copy() {
    let s = &mut Storage::new(Limits {
        entries: 3, name_bytes: 4, open_files: 1, seen_names: 1, ..limits()
    });
    let b = bucket(s);
    let w = &mut work();
    let f = file(b, "test");
    let g = file(b, "b");
    assert_eq!(b.child(&b.root(), "c", File, true, w).err(), Some(Error::Limit));
    assert_eq!(b.child(&b.root(), "oversize", File, true, w).err(), Some(Error::Limit));
    let mut it = b.iterate(&b.root(), w).unwrap();
    assert!(b.next_child(&mut it, w).unwrap().is_some());
    assert_eq!(b.next_child(&mut it, w).err(), Some(Error::Limit));
    fill(b, &f, &[7; 16384]);
    let calls = Cell::new(0);
    let stop = || { calls.set(calls.get() + 1); calls.get() > 6 };
    let cancel = &mut Work::new(65536, &stop, &|_| Permission::Granted, 0);
    assert_eq!(b.writable(&f, true, cancel).err(), Some(Error::Cancelled));
    assert_eq!(b.staged(), 0);
    let mut a = sync(b, &f);
    assert_eq!(b.writable(&g, true, w).err(), Some(Error::Limit));
    let short = &mut Work::new(5, &|| false, &|_| Permission::Granted, 0);
    assert_eq!(b.write_sync(&mut a, b"x", None, short), Err(Error::Limit));
    assert_eq!(a.position(), Ok(0));
    assert_eq!(bytes(b, &f), vec![7; 16384]);
}

#[test]
fn shared_writers_publish_in_close_order() {
    let s = &mut storage();
    let b = bucket(s);
    let f = file(b, "shared");
    fill(b, &f, b"old");
    let w = &mut work();
    let mut first = b.writable(&f, true, w).unwrap();
    let mut second = b.writable(&f, false, w).unwrap();
    b.write(&mut first, Data::Text("g"), None, w).unwrap();
    b.write(&mut second, Data::Text("newer"), None, w).unwrap();
    assert_eq!(b.staged(), 8);
    assert_eq!(bytes(b, &f), b"old");
    b.close(&mut second, |_| Ok(true), w).unwrap();
    assert_eq!(b.usage(), 5);
    assert_eq!(b.staged(), 3);
    assert_eq!(bytes(b, &f), b"newer");
    assert_eq!(b.remove(&b.root(), "shared", false, w), Err(Error::NoModificationAllowed));
    b.close(&mut first, |_| Ok(true), w).unwrap();
    assert_eq!(bytes(b, &f), b"gld");
    assert_eq!(b.usage(), 3);
    assert_eq!(b.staged(), 0);
    assert_eq!(b.size(&sync(b, &f)), Ok(3));
}

#[test]
fn releasing_another_writer_during_copy_returns_staging_space() {
    let s = &mut storage();
    let b = bucket(s);
    let f = file(b, "same");
    let w = &mut work();
    let mut first = b.writable(&f, false, w).unwrap();
    b.write(&mut first, Data::Text("hello"), None, w).unwrap();
    let mut second = b.writable(&f, false, w).unwrap();
    let held = Cell::new(Some(first));
    let calls = Cell::new(0);
    let check = || {
        calls.set(calls.get() + 1);
        if calls.get() == 2 { drop(held.take()); }
        false
    };
    let mut during = Work::new(100, &check, &|_| Permission::Granted, 0);
    b.truncate(&mut second, 4, &mut during).unwrap();
    assert_eq!(b.staged(), 4);
    second.abort();
    assert_eq!(b.staged(), 0);
}
