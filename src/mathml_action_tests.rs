//! What `maction` shows, and the texts of its messages.
use super::*;
use std::collections::HashMap;

fn page(source: &str) -> Document { crate::html::parse(&format!("<!doctype html><body>{source}")) }
fn id(doc: &Document, id: &str) -> usize { (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(id)).unwrap() }

/// The letters that the styles of a page leave in a formula.
fn shown(doc: &Document) -> String {
    let styles = crate::css::compute(doc, &HashMap::new());
    (0..doc.nodes.len()).filter(|&node| crate::mathml::element(doc, node) == Some("mi")
        && doc.nodes.ancestors(node).all(|node| !matches!(doc.nodes[node].kind, NodeKind::Element { .. }) || styles[node].display != crate::css::Display::None))
        .map(|node| message_text(doc, node)).collect()
}

#[test]
fn maction_shows_the_child_that_its_selection_names() {
    for (attributes, letter) in [
        ("", "a"), ("selection=1", "a"), ("selection=2", "b"), ("selection=' 3 '", "c"), ("selection=+2", "b"), ("selection=02", "b"),
        // Errors show the first child.
        ("selection=0", "a"), ("selection=4", "a"), ("selection=9", "a"), ("selection=-1", "a"), ("selection=two", "a"), ("selection=2.0", "a"),
        ("selection=''", "a"), ("selection=+", "a"), ("selection=99999999999999999999999999", "a"),
        ("actiontype=toggle selection=3", "c"), ("actiontype=toggle selection=7", "a"),
        // A kind that nobody knows still selects.
        ("actiontype=highlight selection=2", "b"), ("actiontype=Toggle selection=2", "b"),
        // These always show the first child.
        ("actiontype=tooltip selection=2", "a"), ("actiontype=statusline selection=2", "a"), ("actiontype=input selection=2", "a"),
    ] {
        let doc = page(&format!("<math><maction {attributes}> <mi>a</mi> <!-- no child --> <mi>b</mi> <mi>c</mi></maction><mi>z</mi></math>"));
        assert_eq!(shown(&doc), format!("{letter}z"), "{attributes}");
    }
    assert_eq!(shown(&page("<math><maction selection=2></maction><mi>z</mi></math>")), "z");
    let nested = page("<math><maction selection=2><mi>a</mi><maction selection=3><mi>b</mi><mi>c</mi><mi>d</mi></maction></maction></math>");
    assert_eq!(shown(&nested), "d");
    // Other elements with this attribute show all of their children.
    assert_eq!(shown(&page("<math><mrow selection=2><mi>a</mi><mi>b</mi></mrow></math>")), "ab");
}

#[test]
fn a_toggle_goes_on_to_the_next_child_and_back_to_the_first() {
    let mut doc = page("<math><maction id=t actiontype=toggle><mi>a</mi><mi>b</mi><mi>c</mi></maction></math>");
    let node = id(&doc, "t");
    for (letter, selection) in [("b", "2"), ("c", "3"), ("a", "1"), ("b", "2")] {
        step(&mut doc, node);
        assert_eq!((shown(&doc).as_str(), doc.attr(node, "selection")), (letter, Some(selection)));
    }
    for (start, next) in [("3", "1"), ("8", "2"), ("x", "2")] {
        let mut doc = page(&format!("<math><maction id=t actiontype=toggle selection={start}><mi>a</mi><mi>b</mi><mi>c</mi></maction></math>"));
        let node = id(&doc, "t");
        step(&mut doc, node);
        assert_eq!(doc.attr(node, "selection"), Some(next), "{start}");
    }
}

#[test]
fn a_click_belongs_to_the_innermost_toggle_unless_something_inside_keeps_it() {
    let toggle = |id: &str, content: &str| format!("<maction id={id} actiontype=toggle>{content}<mi>y</mi></maction>");
    let found = |content: &str| {
        let doc = page(&format!("<math>{content}</math>"));
        toggle_at(&doc, id(&doc, "x")).map(|node| doc.attr(node, "id").unwrap().to_owned())
    };
    let x = "<mrow><mi id=x>x</mi></mrow>";
    assert_eq!(found(&toggle("one", x)).as_deref(), Some("one"));
    assert_eq!(found(&toggle("one", &toggle("two", x))).as_deref(), Some("two"));
    // A toggle with one child has nothing to change to.
    assert_eq!(found(&toggle("one", &format!("<maction actiontype=toggle>{x}</maction>"))).as_deref(), Some("one"));
    for other in ["tooltip", "statusline", "input", "highlight"] {
        assert_eq!(found(&format!("<maction actiontype={other}>{x}<mi>y</mi></maction>")), None, "{other}");
        assert_eq!(found(&toggle("one", &format!("<maction actiontype={other}>{x}<mi>y</mi></maction>"))).as_deref(), Some("one"), "{other}");
    }
    for (inner, answer) in [("<a href=/p><b id=x>x</b></a>", None), ("<a><b id=x>x</b></a>", Some("one")), ("<button id=x>x</button>", None), ("<label><b id=x>x</b></label>", None)] {
        assert_eq!(found(&toggle("one", &format!("<mtext>{inner}</mtext>"))).as_deref(), answer, "{inner}");
    }
}

#[test]
fn messages_belong_to_the_first_child_and_the_innermost_action_of_each_kind() {
    let doc = page("<math><maction actiontype=tooltip id=tip><mrow id=row><mi id=a>a</mi>
        <maction actiontype=statusline id=status><mi id=b>b</mi><mtext>  two
          words </mtext></maction><maction actiontype=tooltip><mi id=c>c</mi><mtext>inner</mtext></maction>
        <maction actiontype=tooltip id=none><mi id=d>d</mi></maction></mrow><mtext>outer</mtext></maction><mi id=e>e</mi></math><p id=p>p</p>");
    let hints = Hints::collect(&doc);
    for (name, tip, status) in [
        ("tip", Some("outer"), None), ("row", Some("outer"), None), ("a", Some("outer"), None), ("b", Some("outer"), Some("two words")),
        ("status", Some("outer"), Some("two words")), ("c", Some("inner"), None), ("d", Some("outer"), None), ("e", None, None), ("p", None, None),
    ] {
        assert_eq!(hints.of(id(&doc, name)), (tip, status), "{name}");
    }
    assert_eq!(Hints::collect(&page("<math><maction actiontype=toggle><mi>a</mi><mi>b</mi></maction></math>")), Hints::default());
    let long = page(&format!("<math><maction actiontype=tooltip><mi id=a>a</mi><mtext>{}</mtext></maction></math>", "word ".repeat(5_000)));
    let hints = Hints::collect(&long);
    let text = hints.of(id(&long, "a")).0.unwrap();
    assert!(text.ends_with('\u{2026}') && text.chars().count() <= MESSAGE_LENGTH, "{}", text.chars().count());
}

/// Every child asks which one is shown, and deep actions ask again.
#[test]
fn large_actions_take_time_in_proportion_to_their_size() {
    let source = |count: usize| format!("<math><maction actiontype=tooltip selection={count}>{}</maction></math>", "<mi>a</mi>".repeat(count));
    let doc = crate::html::parse_loaded_document(&format!("<!doctype html><body>{}", source(60_000)), &|| Ok(())).unwrap();
    let start = std::time::Instant::now();
    assert_eq!(Hints::collect(&doc).texts.len(), 1);
    let _ = crate::css::compute(&doc, &HashMap::new());
    assert!(start.elapsed() < std::time::Duration::from_secs(20), "{:?}", start.elapsed());
}

#[test]
fn keys_change_the_text_of_a_part_that_takes_some() {
    let after = |content: &str, keys: &[Edit], chosen: bool| {
        let mut doc = page(&format!("<math><maction id=t actiontype=input>{content}</maction></math>"));
        let node = id(&doc, "t");
        for (at, &key) in keys.iter().enumerate() {
            if let Some((place, text)) = edited(&doc, node, key, chosen && at == 0) { write(&mut doc, place, text).unwrap(); }
        }
        let place = text_place(&doc, node);
        (crate::mathml::element(&doc, place).unwrap().to_owned(), written(&doc, place))
    };
    use Edit::{Back, Clear, Insert};
    for (content, keys, chosen, place, text) in [
        // The first key replaces what is there, and the next ones follow it.
        ("<mi>x</mi>", &[Insert('4'), Insert('2')][..], true, "mi", "42"),
        ("<mn>12</mn>", &[Insert('3')], false, "mn", "123"),
        ("<mn>12</mn>", &[Back], false, "mn", "1"),
        ("<mn>12</mn>", &[Back], true, "mn", ""),
        ("<mn>12</mn>", &[Clear, Insert('7')], false, "mn", "7"),
        ("<mi></mi>", &[Insert('a')], true, "mi", "a"),
        // A sign with its mark goes at once.
        ("<mi>ae\u{301}</mi>", &[Back], false, "mi", "a"),
        // More than one sign can only be replaced, as a whole.
        ("<mfrac><mn>1</mn><mn>2</mn></mfrac>", &[Insert('5'), Insert('6')], false, "maction", "56"),
        ("<mfrac><mn>1</mn><mn>2</mn></mfrac>", &[Back, Insert('6')], false, "maction", "6"),
        ("", &[Insert('5')], false, "maction", "5"),
        ("<mi>x</mi>", &[], true, "mi", "x"),
    ] {
        assert_eq!(after(content, keys, chosen), (place.to_owned(), text.to_owned()), "{content} {keys:?}");
    }
    let doc = page(&format!("<math><maction id=t actiontype=input><mi>{}</mi></maction><maction id=u actiontype=toggle><mi>a</mi></maction></math>", "a".repeat(MESSAGE_LENGTH)));
    assert_eq!(edited(&doc, id(&doc, "t"), Insert('b'), false), None);
    assert!(takes_text(&doc, id(&doc, "t")) && !takes_text(&doc, id(&doc, "u")));
}
