use super::*;
use super::key_tests::{budget, n, path};
use super::store_tests::{book, by_title};
use engine::*;
use engine::Event::*;
use engine::Operation::*;
use keys::Range;
use store::{Direction, Projection};

pub(super) fn database(key: u8) -> Database {
    Database { storage_key: vec![key], name: "library".into() }
}

pub(super) fn event(e: &mut Engine) -> Event {
    e.poll(&mut budget()).unwrap().unwrap()
}

pub(super) fn expect(e: &mut Engine, expected: Event) {
    assert_eq!(event(e), expected);
    e.respond(Dispatch::Normal).unwrap();
}

pub(super) fn initialize(e: &mut Engine, key: u8, unique: bool) -> Id {
    let w = &mut budget();
    let r = e.open(database(key), None, w).unwrap();
    let Upgrade { request, connection, transaction, old: 0, new: 1 } = event(e) else { panic!() };
    assert_eq!(request, r);
    assert_eq!(e.request(r).unwrap().transaction, Some(transaction));
    assert_eq!(e.request(r).unwrap().result(), Ok(&Reply::Connection(connection)));
    assert_eq!(e.databases(&[key]), vec![]);
    let store = e.create_store(transaction, "books".into(), None, true, w).unwrap();
    e.create_index(store, by_title(unique), w).unwrap();
    assert_eq!(e.names(connection).unwrap(), ["books"]);
    e.respond(Dispatch::Normal).unwrap();
    expect(e, Complete(transaction));
    assert_eq!(e.request(r).unwrap().transaction, None);
    expect(e, Success(r));
    connection
}

pub(super) fn begin(e: &mut Engine, c: Id, mode: Mode) -> (Id, Handle) {
    let t = e.begin(c, &["books", "books"], mode, Durability::Default, &mut budget()).unwrap();
    let s = e.object_store(t, "books").unwrap();
    (t, s)
}

#[test]
fn request_order_scope_and_isolation() {
    let e = &mut Engine::new(65536, 100);
    let w = &mut budget();
    let c = initialize(e, 1, false);
    assert_eq!(e.begin(c, &[], Mode::ReadOnly, Durability::Default, w), Err(Error::InvalidAccess));
    assert_eq!(e.begin(c, &["absent"], Mode::ReadOnly, Durability::Default, w), Err(Error::NotFound));
    assert_eq!(e.begin(c, &["books"], Mode::VersionChange, Durability::Default, w), Err(Error::Type));
    let (t, s) = begin(e, c, Mode::ReadWrite);
    let a = e.submit(s, Add(None, book("First")), w).unwrap();
    assert_eq!(e.request(a).unwrap().source, Some(s));
    assert_eq!(e.request(a).unwrap().transaction, Some(t));
    assert_eq!(e.request(a).unwrap().result(), Err(Error::InvalidState));
    assert_eq!(e.request(a).unwrap().error(), Err(Error::InvalidState));
    assert!(!e.request(a).unwrap().done());
    let (reader, rs) = begin(e, c, Mode::ReadOnly);
    assert_eq!(e.submit(rs, Clear, w), Err(Error::ReadOnly));
    let read = e.submit(rs, Count(Range::all()), w).unwrap();
    e.cleanup(reader).unwrap();
    assert_eq!(e.poll(w), Ok(None));
    e.cleanup(t).unwrap();
    assert_eq!(e.object_store(t, "books"), Ok(s));
    assert_eq!(e.submit(s, Clear, w), Err(Error::TransactionInactive));
    assert_eq!(event(e), Success(a));
    assert_eq!(e.request(a).unwrap().result(), Ok(&Reply::Key(n(1))));
    let b = e.submit(s, Add(None, book("Second")), w).unwrap();
    e.respond(Dispatch::Normal).unwrap();
    expect(e, Success(b));
    expect(e, Complete(t));
    expect(e, Success(read));
    assert_eq!(e.request(read).unwrap().result(), Ok(&Reply::Count(2)));
    expect(e, Complete(reader));
    assert_eq!(e.object_store(t, "books"), Err(Error::InvalidState));
    assert_eq!(e.transaction(t).unwrap().names(), ["books"]);
}

#[test]
fn handled_error_survives_unhandled_error_rolls_back() {
    let e = &mut Engine::new(65536, 100);
    let w = &mut budget();
    let c = initialize(e, 1, true);
    for handled in [false, true] {
        let (t, s) = begin(e, c, Mode::ReadWrite);
        let first = e.submit(s, Add(None, book("a")), w).unwrap();
        let duplicate = e.submit(s, Add(None, book("a")), w).unwrap();
        let last = e.submit(s, Add(None, book("b")), w).unwrap();
        e.cleanup(t).unwrap();
        expect(e, Success(first));
        assert_eq!(e.request(first).unwrap().result(), Ok(&Reply::Key(n(1))));
        let failure = event(e);
        assert_eq!(failure, Failure(duplicate, Error::Constraint));
        assert!(failure.bubbles() && failure.cancelable());
        assert_eq!(e.request(duplicate).unwrap().result(), Ok(&Reply::Undefined));
        assert_eq!(e.request(duplicate).unwrap().error(), Ok(Some(Error::Constraint)));
        if handled {
            e.respond(Dispatch::PreventDefault).unwrap();
            expect(e, Success(last));
            assert_eq!(e.request(last).unwrap().result(), Ok(&Reply::Key(n(2))));
            expect(e, Complete(t));
        } else {
            e.respond(Dispatch::Normal).unwrap();
            assert!(!e.request(last).unwrap().done());
            expect(e, Failure(last, Error::Abort));
            expect(e, Abort(t));
            assert_eq!(e.transaction(t).unwrap().error, Some(Error::Constraint));
        }
    }
}

#[test]
fn blocked_upgrade_restores_saved_handles() {
    let e = &mut Engine::new(65536, 100);
    let w = &mut budget();
    let c = initialize(e, 1, false);
    let open = e.open(database(1), Some(3), w).unwrap();
    let queued = e.open(database(1), None, w).unwrap();
    expect(e, VersionChange { connection: c, old: 1, new: Some(3) });
    expect(e, Blocked { request: open, old: 1, new: Some(3) });
    assert_eq!(e.poll(w), Ok(None));
    e.close(c, false).unwrap();
    let Upgrade { transaction: t, connection: upgrading, old: 1, new: 3, .. } = event(e)
        else { panic!() };
    let s = e.object_store(t, "books").unwrap();
    let ix = e.index(s, "by_title").unwrap();
    assert_eq!(e.index(s, "by_title"), Ok(ix));
    e.rename(s, "other".into(), w).unwrap();
    e.rename(ix, "titles".into(), w).unwrap();
    e.delete_index(s, "titles").unwrap();
    let replacement = e.create_index(s, by_title(true), w).unwrap();
    e.delete_store(t, "other").unwrap();
    let fresh = e.create_store(t, "books".into(), Some(path("id")), true, w).unwrap();
    assert_eq!(e.schema(ix), Err(Error::InvalidState));
    e.abort(t).unwrap();
    e.respond(Dispatch::Normal).unwrap();
    assert_eq!(e.connection(upgrading).unwrap().version, 1);
    assert_eq!(e.schema(s).unwrap().name, "books");
    assert_eq!(e.index_spec(ix).unwrap().name, "by_title");
    assert_eq!(e.schema(fresh), Err(Error::InvalidState));
    assert_eq!(e.index_spec(replacement), Err(Error::InvalidState));
    assert_eq!(e.index_names(s).unwrap(), ["by_title"]);
    assert_eq!(e.transaction(t).unwrap().error, None);
    expect(e, Abort(t));
    expect(e, Failure(open, Error::Abort));
    expect(e, Success(queued));
    assert_eq!(e.databases(&[1]), [("library".into(), 1)]);
}

#[test]
fn upgrade_backfill_conflict_after_provisional_success() {
    let e = &mut Engine::new(65536, 100);
    let w = &mut budget();
    let c = initialize(e, 1, false);
    e.close(c, false).unwrap();
    let open = e.open(database(1), Some(2), w).unwrap();
    let Upgrade { transaction: t, .. } = event(e) else { panic!() };
    let s = e.object_store(t, "books").unwrap();
    let a = e.submit(s, Add(None, book("x")), w).unwrap();
    let b = e.submit(s, Add(None, book("x")), w).unwrap();
    e.delete_index(s, "by_title").unwrap();
    let ix = e.create_index(s, by_title(true), w).unwrap();
    assert!(e.index_spec(ix).unwrap().unique);
    e.respond(Dispatch::Normal).unwrap();
    expect(e, Success(a));
    expect(e, Success(b));
    expect(e, Abort(t));
    assert_eq!(e.transaction(t).unwrap().error, Some(Error::Constraint));
    expect(e, Failure(open, Error::Abort));
    let r = e.open(database(1), None, w).unwrap();
    expect(e, Success(r));
    let &Reply::Connection(c) = e.request(r).unwrap().result().unwrap() else { panic!() };
    let (t, s) = begin(e, c, Mode::ReadWrite);
    let a = e.submit(s, Add(None, book("x")), w).unwrap();
    e.cleanup(t).unwrap();
    expect(e, Success(a));
    assert_eq!(e.request(a).unwrap().result(), Ok(&Reply::Key(n(1))));
    expect(e, Complete(t));
}

#[test]
fn partitioned_quota_and_deletion_queue() {
    let e = &mut Engine::new(400, 100);
    let w = &mut budget();
    let c = initialize(e, 1, false);
    let other = initialize(e, 2, false);
    let before = e.usage(&[1]).unwrap();
    let (t, s) = begin(e, c, Mode::ReadWrite);
    let r = e.submit(s, Put(None, book(&"x".repeat(300))), w).unwrap();
    e.cleanup(t).unwrap();
    expect(e, Success(r));
    expect(e, Abort(t));
    assert_eq!(e.transaction(t).unwrap().error, Some(Error::QuotaExceeded));
    assert_eq!(e.usage(&[1]), Ok(before));
    let delete = e.delete_database(database(1), w).unwrap();
    let missing = e.delete_database(database(1), w).unwrap();
    expect(e, VersionChange { connection: c, old: 1, new: None });
    e.close(c, false).unwrap();
    expect(e, Deleted { request: delete, old: 1 });
    expect(e, Deleted { request: missing, old: 0 });
    assert_eq!(e.usage(&[1]), Ok(0));
    assert_eq!(e.usage(&[2]), Ok(before));
    assert!(!e.connection(other).unwrap().closed);
}

#[test]
fn graceful_and_forced_close() {
    let e = &mut Engine::new(65536, 100);
    let w = &mut budget();
    for force in [false, true] {
        let c = initialize(e, force as u8, false);
        let (t, s) = begin(e, c, Mode::ReadWrite);
        let r = e.submit(s, Add(None, book("x")), w).unwrap();
        e.close(c, force).unwrap();
        assert_eq!(e.begin(c, &["books"], Mode::ReadOnly, Durability::Default, w),
            Err(Error::InvalidState));
        if force {
            expect(e, Failure(r, Error::Abort));
            expect(e, Abort(t));
            expect(e, Close(c));
        } else {
            assert!(!e.connection(c).unwrap().closed);
            e.cleanup(t).unwrap();
            expect(e, Success(r));
            expect(e, Complete(t));
        }
        assert!(e.connection(c).unwrap().closed);
        assert_eq!(e.poll(w), Ok(None));
    }
}

#[test]
fn explicit_commit_and_listener_failures() {
    let e = &mut Engine::new(65536, 100);
    let w = &mut budget();
    let c = initialize(e, 1, false);
    for commit in [false, true] {
        let (t, s) = begin(e, c, Mode::ReadWrite);
        let r = e.submit(s, Put(Some(n(1)), book("test")), w).unwrap();
        if commit {
            e.commit(t).unwrap();
            assert_eq!(e.abort(t), Err(Error::InvalidState));
        } else { e.cleanup(t).unwrap(); }
        assert_eq!(event(e), Success(r));
        e.respond(Dispatch::Threw).unwrap();
        expect(e, if commit { Complete(t) } else { Abort(t) });
    }
    let (t, s) = begin(e, c, Mode::ReadWrite);
    let r = e.submit(s, Add(Some(n(1)), book("test")), w).unwrap();
    e.commit(t).unwrap();
    assert_eq!(event(e), Failure(r, Error::Constraint));
    e.respond(Dispatch::PreventDefault).unwrap();
    expect(e, Abort(t));
}

#[test]
fn version_order_and_cancelled_work() {
    let e = &mut Engine::new(65536, 100);
    let w = &mut budget();
    assert_eq!(e.open(database(1), Some(0), w), Err(Error::Type));
    let r = e.open(database(1), Some(4), w).unwrap();
    let Upgrade { connection: c, transaction: t, .. } = event(e) else { panic!() };
    e.respond(Dispatch::Normal).unwrap();
    expect(e, Complete(t));
    expect(e, Success(r));
    let old = e.open(database(1), Some(2), w).unwrap();
    expect(e, Failure(old, Error::Version));
    let r = e.open(database(1), Some(5), w).unwrap();
    expect(e, VersionChange { connection: c, old: 4, new: Some(5) });
    e.cancel(r).unwrap();
    expect(e, Failure(r, Error::Cancelled));
    let c = initialize(e, 2, false);
    let (t, s) = begin(e, c, Mode::ReadWrite);
    let a = e.submit(s, Clear, w).unwrap();
    e.commit(t).unwrap();
    e.cancel(t).unwrap();
    expect(e, Failure(a, Error::Abort));
    expect(e, Abort(t));
    assert_eq!(e.transaction(t).unwrap().error, Some(Error::Cancelled));
    assert_eq!(e.poll(&mut Work::new(w.limits, 100, &|| true)), Err(Error::Cancelled));
    assert_eq!(Engine::new(5, 0).open(database(1), None, w), Err(Error::Limit));
}

#[test]
fn ordered_reads_and_index_handles() {
    let e = &mut Engine::new(65536, 100);
    let w = &mut budget();
    let c = initialize(e, 1, false);
    let (t, s) = begin(e, c, Mode::ReadWrite);
    let ix = e.index(s, "by_title").unwrap();
    let a = e.submit(s, Add(None, book("x")), w).unwrap();
    let b = e.submit(ix, Get(Range::all()), w).unwrap();
    let r = e.submit(ix, GetKey(Range::all()), w).unwrap();
    let d = e.submit(s, Delete(Range::only(n(1))), w).unwrap();
    let f = e.submit(ix, All(Range::all(), Direction::Next, Projection::Key, 0), w).unwrap();
    e.cleanup(t).unwrap();
    for id in [a, b, r, d, f] { expect(e, Success(id)); }
    assert_eq!(e.request(b).unwrap().result(), Ok(&Reply::Value(book("x"))));
    assert_eq!(e.request(r).unwrap().result(), Ok(&Reply::Key(n(1))));
    assert_eq!(e.request(f).unwrap().result(), Ok(&Reply::List(vec![])));
    expect(e, Complete(t));
}
