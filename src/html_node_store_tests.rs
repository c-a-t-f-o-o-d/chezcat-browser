use super::*;

/// A direct write by a test. Only tests can write the list, and the facts are
/// then derived again when they are next used.
#[derive(Default)]
pub(super) struct Written(Option<std::sync::OnceLock<Facts>>);

impl std::ops::DerefMut for NodeStore {
    fn deref_mut(&mut self) -> &mut Vec<Node> { self.written.0 = Some(Default::default()); &mut self.nodes }
}

impl<'a> IntoIterator for &'a mut NodeStore {
    type Item = &'a mut Node;
    type IntoIter = std::slice::IterMut<'a, Node>;
    fn into_iter(self) -> Self::IntoIter { (**self).iter_mut() }
}

impl NodeStore {
    pub(super) fn facts(&self) -> &Facts {
        let Some(derived) = &self.written.0 else { return &self.facts };
        derived.get_or_init(|| { let mut facts = Facts { ids: self.facts.ids.clone(), ..Facts::default() }; facts.derive(&self.nodes); facts })
    }

    pub(super) fn update(&mut self) { if self.written.0.take().is_some() { self.facts.derive(&self.nodes); } }

    /// Record a wrong parent, for checks that refuse an inconsistent tree.
    pub(crate) fn set_wrong_parent(&mut self, node: usize, parent: Option<usize>) { self.update(); self.facts.parents[node] = parent; }

    /// Whether each node is connected.
    pub(crate) fn connections(&self) -> Vec<bool> { (0..self.len()).map(|node| self.connected(node)).collect() }
}

fn free(_: usize) -> Result<(), String> { Ok(()) }

/// Compare every fact with the child lists.
fn check(store: &NodeStore) {
    let mut parents = vec![None; store.len()];
    for (parent, node) in store.iter().enumerate() {
        for (position, &child) in node.children.iter().enumerate() {
            assert_eq!(parents[child].replace((parent, position)), None, "{child} has two parents");
        }
    }
    for (node, listed) in parents.iter().enumerate() {
        let position = store.position(node);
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
    assert_eq!((store.connected(4), store.connected(5)), (false, true));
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
fn a_direct_write_by_a_test_is_seen_by_the_facts() {
    let mut store = sample();
    store[0].children.swap(0, 2);
    let moved = store[2].children.pop().unwrap();
    store[1].children.push(moved);
    assert_eq!((store.parent(5), store.position(3), store[0].children.as_slice()), (Some(1), Some(0), &[3, 2, 1][..]));
    check(&store);
    store[0].children.reverse();
    store.remove(5, &mut free).unwrap();
    check(&store);
}

#[test]
fn operations_of_an_admitted_change_keep_the_facts() {
    let mut store = sample();
    // Replace a list: one node stays, one leaves, and one comes from elsewhere.
    assert_eq!(store.replace_children(0, vec![4, 3, 2]), [1, 2, 3]);
    check(&store);
    assert_eq!((store.parent(1), store[2].children.as_slice(), store.next_sibling(3)), (None, &[5][..], Some(2)));
    store.grow_children(0, Some(Vec::with_capacity(9)));
    assert!(store[0].children.capacity() >= 9 && store[0].children == [4, 3, 2]);
    let capacity = store[0].children.capacity();
    store.place_all_before(&[1, 5, 2], 0, Some(3));
    assert_eq!(store[0].children, [4, 1, 5, 2, 3]);
    check(&store);
    // A record brings its children along, and gives them back.
    let empty = store.add(NodeKind::DocumentFragment, Namespace::None);
    let mut record = Node { kind: NodeKind::DocumentFragment, namespace: Namespace::None, children: vec![5, 1] };
    store.swap_record(empty, &mut record);
    assert_eq!((record.children.len(), store[empty].children.as_slice(), store[0].children.as_slice()), (0, &[5, 1][..], &[4, 2, 3][..]));
    check(&store);
    assert!(!store.connected(5) && store.connected(2) && !store.connected(99));
    store.swap_record(empty, &mut record);
    assert_eq!((store.parent(5), store.parent(1)), (None, None));
    check(&store);
    store.truncate(empty);
    store.clear_children(0);
    assert_eq!((store.len(), store[0].children.capacity(), store.parent(4)), (empty, capacity, None));
    check(&store);
}

#[test]
fn larger_buffers_keep_nodes_and_facts() {
    let mut store = sample();
    let before = format!("{store:?}");
    store.grow(Backing { nodes: Some(Vec::with_capacity(40)), parents: Some(Vec::with_capacity(41)), positions: Some(Vec::with_capacity(42)), id_links: None });
    assert_eq!(format!("{store:?}"), before);
    assert!(store.capacity() >= 40 && store.fact_bytes() >= 41 * size_of::<Option<usize>>() + 42 * size_of::<usize>());
    check(&store);
    let bytes = store.fact_bytes();
    store.grow(Backing::default());
    assert_eq!(store.fact_bytes(), bytes);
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
                assert_eq!(store.connected(node), order.contains(&node));
                if !order.contains(&node) { assert_eq!(store.compare(0, node, &mut free), Ok(None)); }
            }
        }
    }
    assert!(done > 1_000 && refused > 100, "{done} done, {refused} refused");
}

#[test]
fn the_id_index_follows_every_change_of_an_attribute() {
    fn element(id: Option<&str>) -> NodeKind {
        let attrs = id.map(|id| Attribute::unqualified("id".into(), id.to_owned())).into_iter().collect();
        NodeKind::Element { tag: "p".into(), id: None, href: None, attrs, expanded_name: Default::default() }
    }
    let names = ["a", "b", "c", "", "long id \u{20ac}"];
    let mut store = NodeStore::default();
    for node in 0..12 { store.create(element((node % 2 == 0).then(|| names[node % 5])), Namespace::Html).unwrap(); }
    // Two lists only, so that different ids meet in one.
    store.index_ids(8).unwrap();
    let bytes = store.fact_bytes();
    let mut seed = 0x2545_f491u32;
    let mut random = |bound: usize| { seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5; seed as usize % bound };
    for step in 0..4_000 {
        let (node, id) = (random(store.len()), names[random(5)]);
        let NodeKind::Element { attrs, .. } = &store[node].kind else { unreachable!() };
        let slot = attrs.iter().position(|attribute| attribute.name.html_is("id"));
        match random(7) {
            0 => { store.set_attribute(node, slot, Attribute::unqualified("id".into(), id.to_owned())); }
            1 => { if let Some(slot) = slot { store.take_attribute(node, slot).unwrap(); } }
            2 => { store.remove_attribute(node, "id"); }
            3 => { if slot.is_none() { store.add_attribute(node, Attribute::unqualified("id".into(), id.to_owned()), None, None).unwrap(); } }
            4 => { store.swap_record(node, &mut Node { kind: element(Some(id)), namespace: Namespace::Html, children: Vec::new() }); }
            5 => { if store.len() < 20 { store.add(element(Some(id)), Namespace::Html); } }
            _ => { if store.len() > 8 && step % 5 == 0 { store.truncate(store.len() - 1); } }
        }
        for id in names {
            let has = |node: &usize| super::super::node_ids::id(&store[*node]).is_some_and(|known| known.equals(id));
            let mut found: Vec<_> = store.id_candidates(DomStringRef::Scalar(id)).filter(has).collect();
            found.sort_unstable();
            assert_eq!(found, (0..store.len()).filter(has).collect::<Vec<_>>(), "{id:?} after step {step}");
        }
    }
    assert!(store.fact_bytes() >= bytes);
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
    let name = |name: &str| Attribute::unqualified(name.into(), "1".into());
    store.grow_attributes(element, Some(Vec::with_capacity(5)));
    assert!(store.set_attribute(element, None, name("a")).is_none() && store.set_attribute(element, None, name("b")).is_none());
    // A new value keeps the name of its slot.
    assert_eq!(store.set_attribute(element, Some(0), Attribute::unqualified("x".into(), "2".into())), Some(DomString::from("1".to_owned())));
    store.rename_attribute(element, 1, name("c").name);
    store.set_id(element, Some("z".into()));
    assert!(matches!(&store[element].kind, NodeKind::Element { id: Some(id), attrs, .. } if id == "z" && attrs.capacity() >= 5
        && attrs[0].name.html_is("a") && attrs[1].name.html_is("c")));
    assert_eq!(store.take_attribute(element, 0).unwrap().value, DomString::from("2".to_owned()));
    assert!(store.set_attribute(text, None, name("a")).is_none() && store.take_attribute(text, 0).is_none());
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
        assert!(order.iter().all(|&node| document.nodes.connected(node)));
    }
}

#[test]
fn an_image_that_the_parser_puts_into_a_changed_picture_is_noted() {
    let mut store = NodeStore::default();
    let mut make = |tag: &str| store.create(NodeKind::Element { expanded_name: Vec::new(), tag: tag.into(), id: None, href: None, attrs: Vec::new() }, Namespace::Html).unwrap();
    let [first, second, source, early, late, other] = ["picture", "picture", "source", "img", "img", "img"].map(&mut make);
    // The parser puts them in place while nothing asks for changes.
    store.place_before(early, first, None);
    store.note_pictures(Some(Vec::new()));
    store.place_before(source, first, None);
    assert_eq!(store.take_changed_pictures(), [early]);
    let list = store.note_pictures(None);
    store.place_before(late, first, None);
    store.place_before(other, second, None);
    store.note_pictures(list);
    assert_eq!(store.take_changed_pictures(), [late]);
}
