use super::*;
use super::super::engine_tests::{begin, event, expect, initialize};
use super::super::key_tests::{budget, n, path, value};
use super::super::store_tests::book;
use cursor::Movement::*;
use keys::{Node, Properties};
use Direction::*;
use Event::*;
use Operation::*;

fn title(s: &str) -> Key { value(vec![Node::text(s)]).key(&mut budget()).unwrap() }

fn books() -> (Engine, Id) {
    let mut e = Engine::new(65536, 200);
    let c = initialize(&mut e, 1, false);
    let (t, s) = begin(&mut e, c, Mode::ReadWrite);
    let mut requests = Vec::new();
    for name in ["b", "a", "b", "a"] {
        requests.push(e.submit(s, Add(None, book(name)), &mut budget()).unwrap());
    }
    e.cleanup(t).unwrap();
    for r in requests { expect(&mut e, Success(r)); }
    expect(&mut e, Complete(t));
    (e, c)
}

#[test]
fn directions_reuse_and_exhaustion() {
    let (mut e, c) = books();
    let w = &mut budget();
    for (dir, order) in [
        (Next, vec![2, 4, 1, 3]), (Prev, vec![3, 1, 4, 2]),
        (NextUnique, vec![2, 1]), (PrevUnique, vec![1, 2]),
    ] {
        let (t, s) = begin(&mut e, c, Mode::ReadOnly);
        let index = e.index(s, "by_title").unwrap();
        let r = e.open_cursor(index, Range::all(), dir, false, w).unwrap();
        assert_eq!(e.cursor(r).unwrap().source, index);
        assert_eq!(e.cursor(r).unwrap().direction, dir);
        assert_eq!(e.cursor(r).unwrap().key(), Err(Error::InvalidState));
        e.cleanup(t).unwrap();
        for primary in order {
            assert_eq!(event(&mut e), Success(r));
            let cursor = e.cursor(r).unwrap();
            assert_eq!(cursor.request, r);
            assert_eq!(e.request(r).unwrap().result(), Ok(&Reply::Cursor(Some(r))));
            let name = if primary % 2 == 0 { "a" } else { "b" };
            assert_eq!(cursor.primary_key(), Ok(&n(primary)));
            assert_eq!(cursor.key(), Ok(&title(name)));
            assert_eq!(cursor.value(), Ok(&book(name)));
            assert_eq!(e.delete_cursor(r, w), Err(Error::ReadOnly));
            e.move_cursor(r, Continue(None), w).unwrap();
            assert_eq!(e.move_cursor(r, Continue(None), w), Err(Error::InvalidState));
            assert_eq!(e.cursor(r).unwrap().primary_key(), Err(Error::InvalidState));
            assert!(!e.request(r).unwrap().done());
            e.respond(Dispatch::Normal).unwrap();
        }
        expect(&mut e, Success(r));
        assert_eq!(e.request(r).unwrap().result(), Ok(&Reply::Cursor(None)));
        assert_eq!(e.cursor(r).unwrap().value(), Err(Error::InvalidState));
        assert_eq!(e.cursor(r).unwrap().key(), Err(Error::InvalidState));
        expect(&mut e, Complete(t));
    }
}

#[test]
fn key_and_pair_targets() {
    let (mut e, c) = books();
    let w = &mut budget();
    for (dir, first, second, next, a, b) in [
        (Next, 2, 4, 1, "a", "b"), (Prev, 3, 1, 4, "b", "a"),
    ] {
        let (t, s) = begin(&mut e, c, Mode::ReadWrite);
        let ix = e.index(s, "by_title").unwrap();
        let r = e.open_cursor(ix, Range::all(), dir, true, w).unwrap();
        e.cleanup(t).unwrap();
        assert_eq!(event(&mut e), Success(r));
        assert_eq!(e.cursor(r).unwrap().primary_key(), Ok(&n(first)));
        assert_eq!(e.cursor(r).unwrap().value(), Err(Error::InvalidState));
        assert_eq!(e.delete_cursor(r, w), Err(Error::InvalidState));
        assert_eq!(e.update_cursor(r, book("x"), w), Err(Error::InvalidState));
        assert_eq!(e.move_cursor(r, Continue(Some(title(a))), w), Err(Error::Data));
        assert_eq!(e.move_cursor(r, ContinuePrimaryKey(title(a), n(first)), w), Err(Error::Data));
        e.move_cursor(r, ContinuePrimaryKey(title(a), n(second)), w).unwrap();
        e.respond(Dispatch::Normal).unwrap();
        assert_eq!(event(&mut e), Success(r));
        assert_eq!(e.cursor(r).unwrap().primary_key(), Ok(&n(second)));
        e.move_cursor(r, Continue(Some(title(b))), w).unwrap();
        e.respond(Dispatch::Normal).unwrap();
        expect(&mut e, Success(r));
        assert_eq!(e.cursor(r).unwrap().primary_key(), Ok(&n(next)));
        assert_eq!(e.move_cursor(r, Advance(0), w), Err(Error::Type));
        assert_eq!(e.move_cursor(r, Advance(1), w), Err(Error::TransactionInactive));
        expect(&mut e, Complete(t));
    }
}

#[test]
fn live_store_movement_and_bounds() {
    let (mut e, c) = books();
    let w = &mut budget();
    let (t, s) = begin(&mut e, c, Mode::ReadWrite);
    let r = e.open_cursor(s, Range::lower(n(1), true), Next, false, w).unwrap();
    e.cleanup(t).unwrap();
    assert_eq!(event(&mut e), Success(r));
    assert_eq!(e.cursor(r).unwrap().key(), Ok(&n(2)));
    assert_eq!(e.move_cursor(r, ContinuePrimaryKey(n(3), n(3)), w), Err(Error::InvalidAccess));
    let del = e.submit(s, Delete(Range::only(n(3))), w).unwrap();
    let ins = e.submit(s, Add(None, book("e")), w).unwrap();
    e.move_cursor(r, Advance(2), w).unwrap();
    e.respond(Dispatch::Normal).unwrap();
    expect(&mut e, Success(del));
    expect(&mut e, Success(ins));
    expect(&mut e, Success(r));
    assert_eq!(e.cursor(r).unwrap().key(), Ok(&n(5)));
    assert_eq!(e.cursor(r).unwrap().value(), Ok(&book("e")));
    expect(&mut e, Complete(t));
}

#[test]
fn index_cursor_updates_only_effective_record() {
    let (mut e, c) = books();
    let w = &mut budget();
    let (t, s) = begin(&mut e, c, Mode::ReadWrite);
    let ix = e.index(s, "by_title").unwrap();
    let r = e.open_cursor(ix, Range::only(title("a")), Next, false, w).unwrap();
    e.cleanup(t).unwrap();
    assert_eq!(event(&mut e), Success(r));
    let del = e.delete_cursor(r, w).unwrap();
    let update = e.update_cursor(r, book("new"), w).unwrap();
    assert_eq!(e.request(update).unwrap().cursor_source, Some(r));
    assert_eq!(e.request(del).unwrap().cursor_source, Some(r));
    let count = e.submit(ix, Count(Range::only(title("a"))), w).unwrap();
    e.move_cursor(r, Continue(None), w).unwrap();
    e.respond(Dispatch::Normal).unwrap();
    for id in [del, update, count, r] { expect(&mut e, Success(id)); }
    assert_eq!(e.request(update).unwrap().result(), Ok(&Reply::Key(n(2))));
    assert_eq!(e.request(count).unwrap().result(), Ok(&Reply::Count(1)));
    assert_eq!(e.cursor(r).unwrap().primary_key(), Ok(&n(4)));
    expect(&mut e, Complete(t));
}

#[test]
fn compound_keys_are_fresh_and_inline_updates_check_identity() {
    let mut e = Engine::new(65536, 100);
    let w = &mut budget();
    let open = e.open(super::super::engine_tests::database(1), None, w).unwrap();
    let Upgrade { transaction: t, .. } = event(&mut e) else { panic!() };
    let s = e.create_store(t, "objects".into(), Some(path("id")), false, w).unwrap();
    let object = value(vec![
        Node::Object(Properties::from([("id".into(), 1)])),
        Node::Array(vec![Some(2), Some(3)], Properties::new()),
        Node::Date(10.0), Node::Binary(vec![1, 2]),
    ]);
    let a = e.submit(s, Add(None, object.clone()), w).unwrap();
    let r = e.open_cursor(s, Range::all(), PrevUnique, false, w).unwrap();
    e.respond(Dispatch::Normal).unwrap();
    expect(&mut e, Success(a));
    assert_eq!(event(&mut e), Success(r));
    let cursor = e.cursor(r).unwrap();
    let first = cursor.key_value(w).unwrap();
    let second = cursor.primary_value(w).unwrap();
    assert_eq!(first, second);
    assert!(!std::ptr::eq(first.root(), second.root()));
    assert_eq!(e.update_cursor(r, book("missing"), w), Err(Error::Data));
    let u = e.update_cursor(r, object, w).unwrap();
    e.respond(Dispatch::Normal).unwrap();
    expect(&mut e, Success(u));
    expect(&mut e, Complete(t));
    expect(&mut e, Success(open));
}

#[test]
fn key_only_store_reverse_and_abort_during_move() {
    let (mut e, c) = books();
    let w = &mut budget();
    let (t, s) = begin(&mut e, c, Mode::ReadOnly);
    let r = e.open_cursor(s, Range::upper(n(4), true), Prev, true, w).unwrap();
    e.cleanup(t).unwrap();
    assert_eq!(event(&mut e), Success(r));
    assert_eq!(e.cursor(r).unwrap().key(), Ok(&n(3)));
    e.move_cursor(r, Continue(Some(n(1))), w).unwrap();
    e.abort(t).unwrap();
    e.respond(Dispatch::Normal).unwrap();
    expect(&mut e, Failure(r, Error::Abort));
    expect(&mut e, Abort(t));
}

#[test]
fn retained_index_position_and_deleted_source() {
    let mut e = Engine::new(65536, 100);
    let w = &mut budget();
    let open = e.open(super::super::engine_tests::database(1), None, w).unwrap();
    let Upgrade { transaction: t, .. } = event(&mut e) else { panic!() };
    let s = e.create_store(t, "books".into(), None, true, w).unwrap();
    let ix = e.create_index(s, super::super::store_tests::by_title(false), w).unwrap();
    let add = e.submit(s, Add(None, book("a")), w).unwrap();
    let r = e.open_cursor(ix, Range::all(), PrevUnique, false, w).unwrap();
    e.respond(Dispatch::Normal).unwrap();
    expect(&mut e, Success(add));
    assert_eq!(event(&mut e), Success(r));
    assert_eq!(e.move_cursor(r, ContinuePrimaryKey(title("a"), n(2)), w), Err(Error::InvalidAccess));
    let key = e.cursor(r).unwrap().key_value(w).unwrap();
    let primary = e.cursor(r).unwrap().primary_value(w).unwrap();
    assert_eq!(key.compare(&primary, w), Ok(1));
    assert_eq!(value(vec![Node::Null]).compare(&key, w), Err(Error::Data));
    e.delete_index(s, "by_title").unwrap();
    assert_eq!(e.move_cursor(r, Advance(1), w), Err(Error::InvalidState));
    assert_eq!(e.update_cursor(r, book("x"), w), Err(Error::InvalidState));
    e.respond(Dispatch::Normal).unwrap();
    expect(&mut e, Complete(t));
    expect(&mut e, Success(open));
    assert_eq!(e.cursor(r).unwrap().primary_key(), Ok(&n(1)));
}

#[test]
fn cursor_skips_deleted_duplicate_and_tracks_new_neighbor() {
    let (mut e, c) = books();
    let w = &mut budget();
    let (t, s) = begin(&mut e, c, Mode::ReadWrite);
    let ix = e.index(s, "by_title").unwrap();
    let r = e.open_cursor(ix, Range::only(title("a")), Next, false, w).unwrap();
    e.cleanup(t).unwrap();
    assert_eq!(event(&mut e), Success(r));
    let remove = e.submit(s, Delete(Range::only(n(4))), w).unwrap();
    let before = e.submit(s, Put(Some(n(1)), book("a")), w).unwrap();
    let after = e.submit(s, Put(Some(n(3)), book("a")), w).unwrap();
    e.move_cursor(r, Continue(None), w).unwrap();
    e.respond(Dispatch::Normal).unwrap();
    for id in [remove, before, after, r] { expect(&mut e, Success(id)); }
    assert_eq!(e.cursor(r).unwrap().primary_key(), Ok(&n(3)));
    expect(&mut e, Complete(t));
}
