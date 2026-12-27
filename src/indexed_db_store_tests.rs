use super::*;
use super::key_tests::{budget, n, path, value};
use keys::{Key, Node, Properties, Range, Value};
use store::{Direction::*, IndexSpec, Item, Projection, Schema, Store};

pub(super) fn book(title: &str) -> Value {
    value(vec![Node::Object(Properties::from([("title".into(), 1)])), Node::text(title)])
}

pub(super) fn by_title(unique: bool) -> IndexSpec {
    IndexSpec { name: "by_title".into(), path: path("title"), unique, multi_entry: false }
}

fn schema() -> Schema { Schema::new("books".into(), None, true).unwrap() }

fn indexed(unique: bool) -> (Store, Schema) {
    let mut s = Store::new();
    let mut def = schema();
    let spec = by_title(unique);
    s.create_index(5, &spec, &mut budget()).unwrap();
    def.indexes.insert(5, spec);
    (s, def)
}

#[test]
fn books_add_put_unique_and_rollback() {
    let (mut s, def) = indexed(true);
    let w = &mut budget();
    let first = book("Quarry Memories");
    let other = book("Water Buffaloes");
    assert_eq!(s.write(&def, None, first.clone(), true, w), Ok(n(1)));
    let old = s.size();
    assert_eq!(s.write(&def, Some(n(1)), other.clone(), true, w), Err(Error::Constraint));
    assert_eq!(s.write(&def, None, first.clone(), true, w), Err(Error::Constraint));
    assert_eq!(s.size(), old);
    assert_eq!(s.write(&def, None, other.clone(), true, w), Ok(n(2)));
    assert_eq!(s.write(&def, Some(n(2)), first.clone(), false, w), Err(Error::Constraint));
    assert_eq!(s.value(&n(2)), Ok(other));
    s.write(&def, Some(n(1)), book("Updated"), false, w).unwrap();
    let old_key = path("title").extract(&first, w).unwrap().unwrap();
    assert_eq!(s.count(Some(5), &Range::only(old_key), w), Ok(0));
    assert_eq!(s.write(&def, None, first, true, w), Ok(n(3)));
}

#[test]
fn generator_limits_and_clear() {
    let mut s = Store::new();
    let def = schema();
    let w = &mut budget();
    s.write(&def, Some(Key::number(5.8).unwrap()), book("x"), true, w).unwrap();
    s.delete(&Range::all(), w).unwrap();
    assert_eq!(s.size(), 0);
    assert_eq!(s.write(&def, None, book("y"), true, w), Ok(n(6)));
    let max = 9007199254740992.0;
    s.write(&def, Some(Key::number(max - 1.0).unwrap()), book("a"), true, w).unwrap();
    assert_eq!(s.write(&def, None, book("b"), true, w), Key::number(max));
    s.delete(&Range::all(), w).unwrap();
    assert_eq!(s.write(&def, None, book("c"), true, w), Err(Error::Constraint));
    let mut t = Store::new();
    t.write(&def, Some(Key::number(f64::INFINITY).unwrap()), book("d"), true, w).unwrap();
    assert_eq!(t.write(&def, None, book("e"), true, w), Err(Error::Constraint));
}

#[test]
fn inline_preflight_and_fresh_values() {
    let w = &mut budget();
    let def = Schema::new("books".into(), Some(path("meta.id")), true).unwrap();
    let mut s = Store::new();
    let v = book("Water Buffaloes");
    assert_eq!(def.prepare(Some(n(1)), &v, w), Err(Error::Data));
    assert_eq!(def.prepare(None, &v, w), Ok(None));
    assert_eq!(s.write(&def, None, v.clone(), false, w), Ok(n(1)));
    let saved = s.value(&n(1)).unwrap();
    assert_eq!(def.prepare(None, &saved, w), Ok(Some(n(1))));
    assert_eq!(def.prepare(None, &v, w), Ok(None));
    assert_eq!(def.prepare(None, &value(vec![Node::Detached]), w), Err(Error::DataClone));
    assert_eq!(def.prepare(None, &value(vec![Node::Null]), w), Err(Error::Data));
    assert_eq!(Schema::new("x".into(), Some(path("")), true), Err(Error::InvalidAccess));
}

#[test]
fn directional_bulk_and_index_deletion() {
    let (mut s, def) = indexed(false);
    let w = &mut budget();
    for title in ["b", "a", "b", "a"] { s.write(&def, None, book(title), true, w).unwrap(); }
    let all = Range::all();
    for (direction, order) in [
        (Next, vec![2, 4, 1, 3]), (Prev, vec![3, 1, 4, 2]),
        (NextUnique, vec![2, 1]), (PrevUnique, vec![1, 2]),
    ] {
        let keys = s.select(Some(5), &all, direction, Projection::Key, 0, w).unwrap();
        assert_eq!(keys, order.iter().map(|&k| Item::Key(n(k))).collect::<Vec<_>>());
        let first = s.select(Some(5), &all, direction, Projection::Record, 1, w).unwrap();
        let Item::Record(r) = &first[0] else { panic!() };
        assert_eq!(r.primary, n(order[0]));
        assert_ne!(r.primary, r.key);
        assert_eq!(r.value, Some(s.value(&r.primary).unwrap()));
    }
    assert_eq!(s.select(None, &all, Prev, Projection::Value, 1, w), Ok(vec![Item::Value(book("a"))]));
    assert_eq!(s.count(Some(5), &all, w), Ok(4));
    s.delete(&Range::lower(n(2), true), w).unwrap();
    assert_eq!(s.count(Some(5), &all, w), Ok(2));
    s.drop_index(5, w).unwrap();
    assert_eq!(s.count(Some(5), &all, w), Err(Error::NotFound));
    assert_eq!(s.count(None, &all, w), Ok(2));
}

#[test]
fn build_index_over_existing_records() {
    let mut s = Store::new();
    let mut def = schema();
    let w = &mut budget();
    for _ in 0..2 { s.write(&def, None, book("a"), true, w).unwrap(); }
    let size = s.size();
    assert_eq!(s.create_index(1, &by_title(true), w), Err(Error::Constraint));
    assert_eq!(s.size(), size);
    let mut spec = by_title(false);
    spec.multi_entry = true;
    s.create_index(1, &spec, w).unwrap();
    def.indexes.insert(1, spec);
    let array = value(vec![Node::Object(Properties::from([("title".into(), 1)])),
        Node::Array(vec![Some(2), Some(2), Some(3), None], Properties::new()),
        Node::Number(5.0), Node::Number(6.0)]);
    s.write(&def, None, array, true, w).unwrap();
    assert_eq!(s.count(Some(1), &Range::all(), w), Ok(4));
    let size = s.size();
    w.limits.bytes = size;
    assert_eq!(s.write(&def, None, book("b"), false, w), Err(Error::Limit));
    assert_eq!(s.size(), size);
    w.limits.bytes = 1 << 20;
    assert_eq!(s.write(&def, None, book("c"), true, w), Ok(n(4)));
}
