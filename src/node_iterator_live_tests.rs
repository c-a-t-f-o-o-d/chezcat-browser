#[test]
fn throwing_filter_clears_the_temporary_iterator_candidate() {
    let mut runtime = Runtime::for_capacity_test();
    let mut host = NativeTree { removed: false, generation: 0, deny_child: false };
    let filter = runtime.execute("(function(){throw 'stopped';});", &mut host).unwrap();
    let Value::Object(id) = runtime.create_node_iterator(
        &[Value::Host(1), Value::Number(1.0), filter], Value::Host(0), &mut host,
    ).unwrap() else { panic!("iterator") };
    let error = runtime.traverse_node_iterator(id, true, &mut host).unwrap_err();
    assert!(error.exception.is_some());
    let state = runtime.node_iterators.states[&id];
    assert!(state.candidate.is_none() && !state.active);
    assert_eq!((state.reference.node, state.reference.before), (1, true));
}
