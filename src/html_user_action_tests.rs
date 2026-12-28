use super::*;

fn page(markup: &str) -> Document { crate::html::parse(&format!("<!doctype html><html><head></head><body>{markup}</body></html>")) }

fn id(doc: &Document, name: &str) -> usize { (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(name)).unwrap() }

#[test]
fn only_a_state_that_a_selector_has_asked_for_changes_styles() {
    let doc = page("<b id=a>x</b>");
    let (action, a) = (&doc.user_action, id(&doc, "a"));
    assert!(!doc.press(Some(a), By::Pointer) && !action.show_focus(true));
    assert_eq!(action.followed(), Followed::default());
    // A copy asks for both documents.
    let copy = action.copy();
    assert_eq!((copy.ask_pressed(), copy.ask_shown()), (Some(a), true));
    assert_eq!(action.followed(), Followed { pressed: Some(Some(a)), shown: Some(true) });
    assert!(!doc.press(Some(a), By::Pointer) && !action.show_focus(true), "nothing changes");
    assert!(doc.press(None, By::Pointer) && action.show_focus(false));
    assert_eq!(action.followed(), Followed { pressed: Some(None), shown: Some(false) });
    assert_eq!((copy.pressed(), copy.focus_shown()), (Some(a), true), "a copy keeps its state");
}

#[test]
fn a_press_with_a_key_ends_with_the_focus_and_one_with_the_mouse_does_not() {
    let doc = page("<button id=a>x</button>");
    let a = id(&doc, "a");
    doc.user_action.ask_pressed();
    doc.press(Some(a), By::Pointer);
    assert!(!doc.release_key());
    assert_eq!(doc.user_action.pressed(), Some(a));
    doc.press(Some(a), By::Key);
    assert!(doc.release_key());
    assert_eq!(doc.user_action.pressed(), None);
}
