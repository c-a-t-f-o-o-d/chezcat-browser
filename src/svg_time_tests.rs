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

/// A pressed key that types a text.
fn pressed(key: &str) -> crate::scripting::KeyboardInput { crate::scripting::KeyboardInput { down: true, key: key.into(), ..Default::default() } }

#[test]
fn a_key_begins_and_ends_what_waits_for_it() {
    let document = crate::html::parse("<svg><rect><set id=a begin='accessKey(a)' end='accessKey(b)' /><set id=b begin='a.begin' /><set id=c begin='accessKey(a)+5s' restart=never />
        </rect></svg><svg><set id=d begin='accessKey(z)' /></svg><template><svg><set id=e begin='accessKey(a)' /></svg></template>");
    let node = |id: &str| (0..document.nodes.len()).find(|&node| document.attr(node, "id") == Some(id)).unwrap();
    let count = |id: &str| { let given = document.svg_times.given(node(id)); (given.begins.len(), given.ends.len()) };
    // An end without a running interval has no effect, and other keys have none.
    for key in ["b", "x", "A", "Enter", "", "ab"] { assert!(!document.press_animation_key(&pressed(key)), "{key}"); }
    assert!(document.press_animation_key(&pressed("a")));
    assert_eq!(["a", "b", "c", "d"].map(count), [(1, 0), (0, 0), (1, 0), (0, 0)]);
    let given = [document.svg_times.given(node("a")).begins[0], document.svg_times.given(node("c")).begins[0]];
    assert!((given[1] - given[0] - 5.).abs() < 1e-6, "{given:?}");
    assert!(document.press_animation_key(&pressed("b")));
    assert!(!document.press_animation_key(&pressed("b")), "it has ended");
    assert_eq!(["a", "b", "c", "d"].map(count), [(1, 1), (0, 0), (1, 0), (0, 0)]);
}

#[test]
fn commands_and_released_keys_type_nothing() {
    let document = crate::html::parse("<svg><set id=a begin='accessKey(@)' /></svg>");
    let key = pressed("@");
    for input in [crate::scripting::KeyboardInput { down: false, ..key.clone() }, crate::scripting::KeyboardInput { ctrl: true, ..key.clone() },
        crate::scripting::KeyboardInput { alt: true, ..key.clone() }, crate::scripting::KeyboardInput { meta: true, ..key.clone() }] {
        assert!(!document.press_animation_key(&input), "{input:?}");
    }
    // Some layouts type it with AltGr, which is Ctrl and Alt for Windows.
    assert!(document.press_animation_key(&crate::scripting::KeyboardInput { ctrl: true, alt: true, alt_graph: true, ..key }));
    assert!(!crate::html::parse("<p>a").press_animation_key(&pressed("a")));
}

#[test]
fn a_clock_keeps_the_date_of_its_begin() {
    let start = Instant::now() - Duration::from_secs(60);
    let mut clock = Clock::new(start);
    let begun = clock.begun();
    assert!((wallclock::now() - 60_000. - begun).abs() < 5_000.);
    clock.pause(true, Instant::now());
    clock.seek(500., Instant::now());
    clock.pause(false, Instant::now());
    assert_eq!(clock.begun(), begun);
}
