use super::*;

fn free(_: usize) -> Result<(), String> { Ok(()) }

/// Compare every fact with the child lists.
fn check(store: &NodeStore) {
    assert!(!store.stale);
    let mut parents = vec![None; store.len()];
    for (parent, node) in store.iter().enumerate() {
        for (position, &child) in node.children.iter().enumerate() {
            assert_eq!(parents[child].replace((parent, position)), None, "{child} has two parents");
        }
    }
    for (node, listed) in parents.iter().enumerate() {
        let position = store.position(node, &mut free).unwrap();
        assert_eq!(store.parent(node).zip(position), *listed, "node {node}");
    }
}

/// Every node in document order, from a walk over the child lists.
fn walk(store: &NodeStore) -> Vec<usize> {
    let (mut order, mut stack) = (Vec::new(), vec![0]);
    while let Some(node) = stack.pop() { order.push(node); stack.extend(store[node].children.iter().rev()); }
    order
}

/// A root, its children 1, 2 and 3, and the children 4 and 5 of node 2.
fn sample() -> NodeStore {
    let mut store = NodeStore::default();
    for _ in 0..6 { store.create(NodeKind::DocumentFragment, Namespace::None).unwrap(); }
    for (node, parent) in [(1, 0), (2, 0), (3, 0), (4, 2), (5, 2)] { store.insert(node, parent, None, &mut free).unwrap(); }
    check(&store);
    store
}

#[test]
fn each_operation_keeps_the_facts_and_returns_its_change() {
    let mut store = sample();
    let place = |parent, position, previous, next| Some(Place { parent, position, previous, next });
    assert_eq!(store.insert(5, 0, Some(1), &mut free), Ok(Moved { node: 5, from: place(2, 1, Some(4), None), to: place(0, 0, None, Some(1)) }));
    check(&store);
    // Moves within one parent, forwards, backwards, to the end and in place.
    assert_eq!(store.insert(5, 0, Some(3), &mut free), Ok(Moved { node: 5, from: place(0, 0, None, Some(1)), to: place(0, 2, Some(2), Some(3)) }));
    check(&store);
    assert_eq!(store.insert(3, 0, Some(2), &mut free), Ok(Moved { node: 3, from: place(0, 3, Some(5), None), to: place(0, 1, Some(1), Some(2)) }));
    assert_eq!(store.insert(1, 0, None, &mut free), Ok(Moved { node: 1, from: place(0, 0, None, Some(3)), to: place(0, 3, Some(5), None) }));
    assert_eq!(store.insert(2, 0, Some(2), &mut free), Ok(Moved { node: 2, from: place(0, 1, Some(3), Some(5)), to: place(0, 1, Some(3), Some(5)) }));
    check(&store);
    assert_eq!(store.remove(2, &mut free), Ok(Moved { node: 2, from: place(0, 1, Some(3), Some(5)), to: None }));
    assert_eq!(store.remove(2, &mut free), Ok(Moved { node: 2, from: None, to: None }));
    check(&store);
    assert_eq!((store.connected(4, &mut free), store.connected(5, &mut free)), (Ok(false), Ok(true)));
    assert_eq!(store.move_children(0, 4, &mut free), Ok((0, 3)));
    assert_eq!(store.move_children(4, 2, &mut free), Ok((1, 3)));
    assert_eq!(store[2].children, [4, 3, 5, 1]);
    check(&store);
}

#[test]
fn a_refused_operation_changes_nothing() {
    let mut store = sample();
    let before = format!("{store:?}");
    let refusals = [store.insert(2, 4, None, &mut free), store.insert(2, 2, None, &mut free), store.insert(1, 0, Some(4), &mut free)];
    for (refusal, name) in refusals.iter().zip(["HierarchyRequestError", "HierarchyRequestError", "NotFoundError"]) {
        assert!(refusal.as_ref().unwrap_err().starts_with(name), "{refusal:?}");
    }
    assert!(store.move_children(2, 4, &mut free).unwrap_err().starts_with("HierarchyRequestError"));
    // Stop at each step in turn until the allowance is enough.
    let mut stops = 0;
    for allowance in 0.. {
        let mut left = allowance;
        let result = store.insert(4, 0, Some(1), &mut |units| { left = usize::checked_sub(left, units).ok_or("stop")?; Ok(()) });
        if result.is_ok() { break; }
        stops += 1;
        assert_eq!(format!("{store:?}"), before);
        check(&store);
    }
    assert!(stops > 2);
    check(&store);
}

#[test]
fn a_direct_write_makes_the_facts_stale_until_they_are_derived_again() {
    let mut store = sample();
    store[0].children.swap(0, 2);
    let moved = store[2].children.pop().unwrap();
    store[1].children.push(moved);
    assert!(store.stale);
    store.refresh().unwrap();
    check(&store);
    assert_eq!((store.parent(5), store[0].children.as_slice()), (Some(1), &[3, 2, 1][..]));
    // An operation derives them itself.
    store[0].children.reverse();
    store.remove(5, &mut free).unwrap();
    check(&store);
    store[1].children.push(9);
    assert!(store.refresh().is_err() && store.stale);
    store[1].children[0] = 2;
    assert!(store.refresh().is_err() && store.stale);
}

#[test]
fn random_changes_keep_the_facts_and_the_order() {
    let mut store = NodeStore::default();
    for _ in 0..40 { store.create(NodeKind::DocumentFragment, Namespace::None).unwrap(); }
    let mut seed = 0x2545_f491u32;
    let mut random = |bound: usize| { seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5; seed as usize % bound };
    let (mut done, mut refused) = (0, 0);
    for step in 0..4_000 {
        let (node, parent) = (1 + random(39), random(40));
        let result = match random(8) {
            0 => store.remove(node, &mut free).map(drop),
            1 if step % 9 == 0 => store.move_children(node, parent, &mut free).map(drop),
            _ => {
                let count = store[parent].children.len();
                let before = (count > 0 && random(3) > 0).then(|| store[parent].children[random(count)]);
                store.insert(node, parent, before, &mut free).map(drop)
            }
        };
        if result.is_ok() { done += 1; } else { refused += 1; }
        check(&store);
        if step % 50 == 0 {
            let order = walk(&store);
            for (one_at, &one) in order.iter().enumerate() {
                for (two_at, &two) in order.iter().enumerate() { assert_eq!(store.compare(one, two, &mut free), Ok(Some(one_at.cmp(&two_at)))); }
            }
            for node in 0..40 {
                assert_eq!(store.connected(node, &mut free), Ok(order.contains(&node)));
                if !order.contains(&node) { assert_eq!(store.compare(0, node, &mut free), Ok(None)); }
            }
        }
    }
    assert!(done > 1_000 && refused > 100, "{done} done, {refused} refused");
}

#[test]
fn settling_drops_nodes_outside_the_tree_and_orders_the_rest() {
    let mut store = sample();
    store.insert(5, 0, Some(1), &mut free).unwrap();
    store.remove(3, &mut free).unwrap();
    let mut numbers = Vec::new();
    assert_eq!(store.settle(true, 8, &|| Ok(()), |new, count| { numbers = new[..].to_vec(); assert_eq!(count, 5); Ok(()) }), Ok(true));
    assert_eq!(numbers, [0, 2, 3, 5, 4, 1]);
    assert_eq!((store.len(), walk(&store)), (5, vec![0, 1, 2, 3, 4]));
    check(&store);
    let keep = |_: &[usize], _| -> Result<(), String> { unreachable!("nothing was renumbered") };
    assert_eq!(store.settle(false, 8, &|| Ok(()), keep), Ok(true));
    assert_eq!(store.settle(false, 1, &|| Ok(()), keep), Ok(false));
}

#[test]
fn changes_of_one_node_return_the_old_content() {
    let mut store = sample();
    let element = NodeKind::Element { tag: "p".into(), expanded_name: Vec::new(), id: None, href: None, attrs: Vec::new() };
    let element = store.create(element, Namespace::Html).unwrap();
    store.add_attribute(element, Attribute::unqualified("id".into(), "a".into()), Some("a".into()), None).unwrap();
    assert!(matches!(&store[element].kind, NodeKind::Element { id: Some(id), attrs, .. } if id == "a" && attrs.len() == 1));
    assert_eq!(store.remove_attribute(element, "id").unwrap().value, DomString::from("a".to_owned()));
    assert!(store.remove_attribute(element, "id").is_none() && store.set_text(element, "b".to_owned().into()).is_none());
    let text = store.create(NodeKind::Text("a".to_owned().into()), Namespace::None).unwrap();
    assert_eq!(store.append_text(text, "b"), Ok(true));
    assert_eq!(store.append_text(element, "b"), Ok(false));
    assert_eq!(store.set_text(text, "c".to_owned().into()), Some(DomString::from("ab".to_owned())));
    check(&store);
}

#[test]
fn a_parsed_document_starts_with_its_facts() {
    for source in [
        "<!doctype html><html lang=en><head><title>t</title></head><body><p>one<p>two<ul><li>a<li>b</ul></body></html>",
        "<body id=a><p><b><i>x</b>y</i><table>z<tr><td>1</table><body class=c id=b>",
        "<details name=g open></details><details name=g open></details><a><div><a>x</div></a>",
    ] {
        let document = super::super::parse_loaded_document_with_scripting(source, true, &|| Ok(())).unwrap();
        check(&document.nodes);
        let order = walk(&document.nodes);
        assert_eq!(order.len(), document.nodes.len());
        assert!(order.iter().all(|&node| document.nodes.connected(node, &mut free) == Ok(true)));
    }
}
