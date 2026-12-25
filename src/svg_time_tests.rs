use super::*;

#[test]
fn clocks_pause_and_move() {
    let start = Instant::now();
    let after = |seconds: f64| start + Duration::from_secs_f64(seconds);
    let mut clock = Clock::new(start);
    assert_eq!((clock.at(after(2.5)), clock.reaches(4.), clock.passed(after(1.)), clock.passed(start)), (2.5, Some(after(4.)), Some(1.), None));
    clock.pause(true, after(3.));
    assert_eq!((clock.at(after(9.)), clock.reaches(4.), clock.paused()), (3., None, true));
    clock.seek(7., after(9.));
    assert_eq!((clock.at(after(10.)), clock.paused()), (7., true));
    clock.pause(false, after(10.));
    assert_eq!((clock.at(after(11.)), clock.reaches(8.5), clock.reaches(1.)), (8., Some(after(11.5)), Some(after(10.))));
    assert_eq!(clock.reaches(f64::MAX), None);
}

#[test]
fn given_times_are_kept_for_each_element_and_change_the_count() {
    let store = Store::default();
    let before = store.changes();
    store.give(4, false, 1.);
    store.give(4, true, 2.);
    store.give(5, false, 3.);
    assert_eq!((store.given(4), store.given(5), store.given(6)),
        (Given { begins: vec![1.], ends: vec![2.] }, Given { begins: vec![3.], ends: vec![] }, Given::default()));
    assert_ne!(store.changes(), before);
    for time in 0..MAX_GIVEN { store.give(5, false, time as f64); }
    assert_eq!((store.given(5).begins.len(), store.given(5).begins[0]), (MAX_GIVEN, 0.));
}

#[test]
fn the_outermost_svg_element_holds_the_clock() {
    let document = crate::html::parse("<svg id=a><g><svg id=b><set id=c /></svg><foreignObject><svg id=d><set id=e /></svg></foreignObject></g></svg><p id=f>");
    let node = |id: &str| (0..document.nodes.len()).find(|&node| document.attr(node, "id") == Some(id)).unwrap();
    assert_eq!(["a", "b", "c"].map(|id| document.drawing_root(node(id))), [Some(node("a")); 3]);
    assert_eq!(document.drawing_root(node("f")), None);
    assert_eq!(["a", "c", "e", "f"].map(|id| document.is_animation(node(id))), [false, true, true, false]);
}
