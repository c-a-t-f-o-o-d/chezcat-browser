use super::*;

#[test]
fn every_supported_property_has_its_longhands_in_the_table() {
    for name in supports::PROPERTIES {
        let name = match *name { "font-stretch" => "font-width", "word-wrap" => "overflow-wrap", name => name };
        assert!(!places(name, false).is_empty(), "{name}");
    }
    for (name, parts) in SHORTHANDS {
        assert!(place(name).is_none(), "{name}");
        assert_eq!(places(name, false).len(), parts.len(), "{name}");
    }
    for (at, longhand) in LONGHANDS.iter().enumerate() { assert_eq!(place(longhand.name), Some(at), "{}", longhand.name); }
}

#[test]
fn logical_names_stand_for_the_sides_of_the_direction() {
    let names = |name: &str, rtl| places(name, rtl).into_iter().map(|at| LONGHANDS[at].name).collect::<Vec<_>>();
    assert_eq!(names("margin-inline-start", false), ["margin-left"]);
    assert_eq!(names("margin-inline-start", true), ["margin-right"]);
    assert_eq!(names("padding-block", false), ["padding-top", "padding-bottom"]);
}

#[test]
fn all_leaves_direction_unicode_bidi_and_custom_properties() {
    let names: Vec<_> = places("all", false).into_iter().map(|at| LONGHANDS[at].name).collect();
    assert_eq!(names.len(), LONGHANDS.len() - 2);
    assert!(!names.contains(&"direction") && !names.contains(&"unicode-bidi"));
    assert!(places("--theme", false).is_empty());
}

/// The flags against the values that a child has without declarations.
#[test]
fn inherited_properties_are_those_that_a_child_takes_over() {
    let base = Style::default();
    for longhand in LONGHANDS.iter().filter(|longhand| longhand.take.is_some()) {
        let Some((_, value, _)) = defaulting::tests::VALUES.iter().find(|(name, ..)| *name == longhand.name) else { panic!("{} has no value", longhand.name) };
        if longhand.name == "touch-action" { continue; }
        // A flex container would change the display of its child.
        let value = if longhand.name == "display" { &"table" } else { value };
        let document = crate::html::parse(&format!("<div style='{}:{value}'><i id=t></i></div>", longhand.name));
        let styles = compute(&document, &HashMap::new());
        let child = &styles[document.nodes.iter().position(|node| matches!(&node.kind, NodeKind::Element { tag, .. } if tag == "i")).unwrap()];
        let (mut own, mut initial) = (base.clone(), base.clone());
        let mut status = Status::INITIAL;
        let take = longhand.take.unwrap();
        take((&mut own, &mut status), (child, &Status::INITIAL));
        take((&mut initial, &mut status), (&base, &Status::INITIAL));
        // `i` has a look of its own for this one, and lines are drawn through.
        if matches!(longhand.name, "font-style" | "text-decoration-line") { continue; }
        assert_eq!(format!("{own:?}") != format!("{initial:?}"), longhand.inherited, "{}", longhand.name);
    }
}
