use super::*;
use keys::*;

pub(super) fn budget() -> Work<'static> {
    Work::new(Limits { bytes: 1 << 22, depth: 4096, items: 65536 }, 1 << 28, &|| false)
}

pub(super) fn n(i: i32) -> Key { Key::number(f64::from(i)).unwrap() }

pub(super) fn value(nodes: Vec<Node>) -> Value { Value::new(nodes, 0, &mut budget()).unwrap() }

pub(super) fn path(s: &str) -> Path { Path::single(s, &mut budget()).unwrap() }

fn key(nodes: Vec<Node>) -> Result<Key> { value(nodes).key(&mut budget()) }

fn array(items: &[usize]) -> Node {
    Node::Array(items.iter().copied().map(Some).collect(), Properties::new())
}

#[test]
fn typed_order_and_round_trip() {
    let numbers = [Key::number(f64::NEG_INFINITY).unwrap(), n(-1), n(0),
        Key::number(f64::INFINITY).unwrap()];
    assert_eq!(Key::number(-0.0).unwrap().compare(&n(0)), 0);
    let mut keys = numbers.to_vec();
    for input in [
        vec![Node::Date(-1.0)], vec![Node::Date(1.0)], vec![Node::text("")],
        vec![Node::text("𐀀")], vec![Node::String(vec![0xe000])],
        vec![Node::Binary(vec![0])], vec![Node::Binary(vec![0, 255])],
        vec![array(&[])], vec![array(&[1]), Node::Number(1.0)],
        vec![array(&[1, 1]), Node::Number(1.0)], vec![array(&[1]), array(&[])],
    ] {
        keys.push(key(input).unwrap());
    }
    for pair in keys.windows(2) {
        assert_eq!(pair[0].compare(&pair[1]), -1);
        assert_eq!(pair[1].compare(&pair[0]), 1);
    }
    for k in keys {
        let v = k.value(&mut budget()).unwrap();
        assert_eq!(v.key(&mut budget()).unwrap(), k);
        assert!(!std::ptr::eq(v.root(), k.value(&mut budget()).unwrap().root()));
    }
}

#[test]
fn invalid_and_shared_arrays() {
    for invalid in [vec![Node::Number(f64::NAN)], vec![Node::Date(f64::NAN)],
        vec![Node::Detached], vec![array(&[0])], vec![array(&[1, 1]), array(&[])],
        vec![array(&[1]), Node::Null], vec![Node::Array(vec![None], Properties::new())]] {
        assert_eq!(key(invalid), Err(Error::InvalidValue));
    }
    for invalid in [Node::Bool(false), Node::Object(Properties::new()), Node::Shared] {
        assert_eq!(key(vec![invalid]), Err(Error::InvalidType));
    }
    assert_eq!(Value::scalar(array(&[2]), &mut budget()), Err(Error::DataClone));
}

#[test]
fn range_endpoints_and_optional_queries() {
    let r = Range::bound(n(1), n(3), false, true).unwrap();
    assert!(r.includes(&n(1)) && r.includes(&n(2)) && !r.includes(&n(3)));
    assert!(!Range::bound(n(1), n(1), true, false).unwrap().includes(&n(1)));
    assert_eq!(Range::bound(n(3), n(1), false, false), Err(Error::Data));
    assert_eq!(Range::lower(n(1), false).bounds(), (Some(&n(1)), None, false, true));
    assert_eq!(Range::upper(n(2), true).bounds(), (None, Some(&n(2)), true, true));
    assert!(Range::only(n(2)).includes(&n(2)));
    let null = value(vec![Node::Null]);
    assert_eq!(Range::query(&null, false, &mut budget()), Ok(Range::all()));
    assert_eq!(Range::query(&null, true, &mut budget()), Err(Error::Data));
}

#[test]
fn paths_and_inline_injection() {
    for bad in [".", "x.", "1x", "a..b", "x y", "😺", "a[0]"] {
        assert_eq!(Path::single(bad, &mut budget()), Err(Error::Syntax));
    }
    assert!(Path::list(Vec::new(), &mut budget()).is_err());
    let w = &mut budget();
    let v = value(vec![Node::Object(Properties::from([("title".into(), 1)])), Node::text("🙂")]);
    assert_eq!(path("title.length").extract(&v, w), Ok(Some(n(2))));
    assert_eq!(path("constructor").extract(&v, w), Ok(None));
    assert_eq!(path("title.id").inject(&v, 1.0, w), Err(Error::Data));
    let id = path("書籍.$_id");
    let copy = id.inject(&v, 42.0, w).unwrap();
    assert_eq!(id.extract(&copy, w), Ok(Some(n(42))));
    assert_eq!(id.extract(&v, w), Ok(None));
    let pair = Path::list(vec!["書籍.$_id".into(), "title.length".into()], w).unwrap();
    assert_eq!(pair.extract(&copy, w).unwrap(), Some(key(vec![
        array(&[1, 2]), Node::Number(42.0), Node::Number(2.0)]).unwrap()));
    assert_eq!(path("").extract(&v, w), Err(Error::Data));
    let file = value(vec![Node::Blob { bytes: vec![1, 2], mime: "text/plain".into(),
        file: Some(("note".into(), 45)) }]);
    assert_eq!(path("size").extract(&file, w), Ok(Some(n(2))));
    assert_eq!(path("name.length").extract(&file, w), Ok(Some(n(4))));
    assert_eq!(path("lastModified").extract(&file, w), Ok(Some(n(45))));
}

#[test]
fn outer_expansion_preserves_nested_keys() {
    let v = value(vec![Node::Array(vec![None, Some(1), Some(2), Some(2), Some(3)],
        Properties::new()), Node::Bool(true), Node::Number(4.0), array(&[2])]);
    let set = path("").index_keys(&v, true, &mut budget()).unwrap();
    assert_eq!(set, BTreeSet::from([n(4), key(vec![array(&[1]), Node::Number(4.0)]).unwrap()]));
}

#[test]
fn bounded_iterative_conversion() {
    let mut nodes: Vec<_> = (1..=3000).map(|i| array(&[i])).collect();
    nodes.push(Node::Number(0.0));
    let v = value(nodes);
    let mut w = budget();
    let k = v.key(&mut w).unwrap();
    assert_eq!(k.value(&mut w).unwrap(), v);
    w.limits.depth = 2999;
    assert_eq!(v.key(&mut w), Err(Error::Limit));
    assert_eq!(v.key(&mut Work::new(w.limits, 1, &|| false)), Err(Error::Limit));
    assert_eq!(v.key(&mut Work::new(w.limits, 20, &|| true)), Err(Error::Cancelled));
}
