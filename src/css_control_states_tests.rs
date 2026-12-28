use super::*;
use crate::html::Document;

fn page(markup: &str) -> (Document, Forms) {
    let doc = crate::html::parse(&format!("<!doctype html><html><head></head><body>{markup}</body></html>"));
    let forms = Forms::new(&doc);
    (doc, forms)
}

fn node(doc: &Document, id: &str) -> usize { (0..doc.nodes.len()).find(|&node| doc.attr(node, "id") == Some(id)).unwrap() }

fn found(doc: &Document, controls: Option<&dyn Controls>, selector: &str) -> String {
    let nodes: Vec<usize> = (0..doc.nodes.len()).filter(|&node| matches!(doc.nodes[node].kind, NodeKind::Element { .. })).collect();
    let mut budget = usize::MAX;
    let nodes = super::super::query_all(doc, selector, &nodes, controls, &mut budget).unwrap();
    nodes.iter().filter_map(|&node| doc.attr(node, "id")).collect::<Vec<_>>().join(" ")
}

fn ids(doc: &Document, forms: &Forms, selector: &str) -> String { found(doc, Some(&Live::new(doc, forms, no_messages)), selector) }

#[test]
fn a_box_is_undetermined_checked_or_neither() {
    let (doc, mut forms) = page("<input id=a type=checkbox><input id=b type=checkbox checked><input id=c type=checkbox checked>\
        <form id=f><input id=d type=radio name=x><input id=e type=radio name=x></form><input id=g type=radio name=x checked><input id=h type=radio name=x>\
        <input id=i type=radio><input id=j type=radio><input id=k value=x><progress id=l></progress><progress id=m value=1></progress>\
        <select><option id=n>1<option id=o>2</select><svg><progress id=p></progress></svg><button id=q>x</button>");
    forms.controls.get_mut(&node(&doc, "c")).unwrap().indeterminate = true;
    for (selector, expected) in [
        (":indeterminate", "c d e i j l"), (":unchecked", "a h o"), (":checked", "b c g n"), (":INDETERMINATE:not(progress)", "c d e i j"),
        ("input:not(:indeterminate,:checked,:unchecked)", "k"), (":checked:indeterminate", "c"), ("form:has(:indeterminate)", "f"),
    ] { assert_eq!(ids(&doc, &forms, selector), expected, "{selector}"); }
    // One checked button decides for its whole group and for no other.
    forms.toggle(node(&doc, "e"));
    forms.toggle(node(&doc, "i"));
    forms.toggle(node(&doc, "c"));
    let (select, option) = (forms.controls.iter().find(|(_, control)| control.kind == Kind::Select).map(|(&node, _)| node).unwrap(), node(&doc, "o"));
    assert!(forms.select_option(select, 1).unwrap());
    assert_eq!(ids(&doc, &forms, ":indeterminate"), "j l");
    assert_eq!(ids(&doc, &forms, ":unchecked"), "a c d h n");
    assert_eq!(ids(&doc, &forms, "option:checked"), doc.attr(option, "id").unwrap());
}

#[test]
fn a_placeholder_shows_in_an_empty_field() {
    let (doc, mut forms) = page("<input id=a placeholder=x><input id=b placeholder=x value=y><input id=c><input id=d placeholder=''><input id=e placeholder=' '>\
        <textarea id=f placeholder=x></textarea><textarea id=g placeholder=x>y</textarea><input id=h type=checkbox placeholder=x><input id=i type=password placeholder=x>\
        <select id=j placeholder=x></select><input id=k type=email placeholder=x readonly><input id=l placeholder='&#10;'><p id=m placeholder=x></p>");
    assert_eq!(ids(&doc, &forms, ":placeholder-shown"), "a e f i k");
    assert_eq!(ids(&doc, &forms, "input:not(:placeholder-shown)"), "b c d h l");
    forms.controls.get_mut(&node(&doc, "a")).unwrap().value.insert("z", 100);
    forms.controls.get_mut(&node(&doc, "g")).unwrap().value.chars.clear();
    assert_eq!(ids(&doc, &forms, ":placeholder-shown"), "e f g i k");
}

#[test]
fn a_control_is_valid_or_not_and_its_form_with_it() {
    let (doc, mut forms) = page("<form id=f1><fieldset id=s1><input id=a required><input id=b required value=x></fieldset><fieldset id=s2><textarea id=c>x</textarea></fieldset></form>\
        <form id=f2><input id=d type=email value=no><input id=e type=email value=a@b.c><input id=g type=url value=no><input id=h pattern='[a-z]+' value=a1><input id=i pattern='[a-z]+' value=ab><input id=j pattern='(' value=x></form>\
        <form id=f3><input id=k type=checkbox required><input id=l type=radio name=r required><input id=m type=radio name=r><select id=n required><option value=''>-<option>1</select></form>\
        <form id=f4><input id=o required disabled><input id=p required readonly><input id=q type=hidden required><button id=r>x</button><button id=t type=button>x</button>\
            <input id=u type=reset><datalist><input id=v required></datalist><fieldset id=s3 disabled><input id=w required></fieldset></form>\
        <form id=f5></form><input id=x form=f5 required><p id=y>x</p><input id=z type=number required>");
    let (valid, invalid) = ("s2 c e i j b f4 r s3", "f1 s1 a f2 d g h f3 k l m n f5 x");
    let sorted = |text: &str| { let mut words: Vec<_> = text.split(' ').map(str::to_owned).collect(); words.sort(); words.join(" ") };
    assert_eq!(sorted(&ids(&doc, &forms, ":valid")), sorted(valid));
    assert_eq!(sorted(&ids(&doc, &forms, ":invalid")), sorted(invalid));
    assert_eq!(ids(&doc, &forms, ":valid:invalid"), "");
    // A message of a script makes a control invalid, but only one that is checked.
    let told = [node(&doc, "b"), node(&doc, "o"), node(&doc, "z")];
    let messages = || told.into_iter().collect::<HashSet<_>>();
    assert_eq!(found(&doc, Some(&Live::new(&doc, &forms, messages)), "#b:invalid,#o:invalid,#z:invalid,#f4:invalid"), "b z");
    forms.controls.get_mut(&node(&doc, "a")).unwrap().value.insert("z", 100);
    forms.toggle(node(&doc, "m"));
    assert_eq!(ids(&doc, &forms, "#f1:valid,#s1:valid,#a:valid,#l:valid,#m:valid,#f3:invalid"), "f1 s1 a f3 l m");
    // Nobody knows the state of controls without their form.
    for selector in ["input:valid", "input:invalid", ":placeholder-shown", "input:indeterminate", "form:valid"] {
        assert_eq!(found(&doc, None, selector), "", "{selector}");
    }
}

#[test]
fn a_pass_that_runs_out_of_work_reports_it() {
    let (doc, forms) = page(&format!("<form>{}</form>", "<input required pattern='[a-z]+' value=abc>".repeat(200)));
    let live = Live::new(&doc, &forms, no_messages);
    for state in [State::Valid, State::Invalid] {
        let mut budget = 500;
        assert_eq!((live.state(node_of(&doc, "form"), state, &mut budget), budget), (None, 0));
    }
    let mut budget = usize::MAX;
    assert_eq!(live.state(node_of(&doc, "form"), State::Valid, &mut budget), Some(true));
}

fn node_of(doc: &Document, name: &str) -> usize {
    (0..doc.nodes.len()).find(|&node| matches!(&doc.nodes[node].kind, NodeKind::Element { tag, .. } if tag == name)).unwrap()
}

#[test]
fn a_control_tells_whether_it_is_right_after_the_user_has_worked_with_it() {
    let (doc, mut forms) = page("<form id=f><input id=a required><input id=b value=x><input id=c type=email value=no><textarea id=d required></textarea>\
        <select id=e required><option value=''>-<option>1</select><input id=g type=checkbox required><input id=h required readonly><input id=i required disabled>\
        <input id=j type=hidden><input id=k type=submit><button id=l>x</button><input id=m type=number></form><input id=n required><p id=o></p>");
    let states = |forms: &Forms| [":user-valid", ":user-invalid", ":not(:user-valid,:user-invalid)"].map(|selector| ids(&doc, forms, &format!("form :is(input,textarea,select,button){selector},input{selector},form{selector}")));
    let all = "f a b c d e g h i j k l m n";
    assert_eq!(states(&forms), ["", "", all]);
    // One control alone, and then every control of the form.
    forms.show_validity(node(&doc, "a"));
    forms.show_validity(node(&doc, "b"));
    forms.show_validity(node(&doc, "l"));
    forms.show_validity(node(&doc, "o"));
    assert_eq!(states(&forms), ["b", "a", "f c d e g h i j k l m n"]);
    assert!(forms.show_validity_of_form(node(&doc, "f")));
    assert!(!forms.show_validity_of_form(node(&doc, "f")));
    assert_eq!(states(&forms), ["b k", "a c d e g", "f h i j l m n"]);
    // It follows the value from there on.
    forms.script_set_value(node(&doc, "a"), "x").unwrap();
    forms.toggle(node(&doc, "g"));
    assert_eq!(states(&forms), ["a b g k", "c d e", "f h i j l m n"]);
    assert_eq!(ids(&doc, &forms, "form:has(:USER-INVALID)"), "f");
}

#[test]
fn a_filled_field_is_marked_until_its_text_changes() {
    let (doc, mut forms) = page("<input id=a><input id=b type=password><input id=c value=x>");
    let filled = |forms: &Forms| { let found = ids(&doc, forms, ":autofill"); assert_eq!(found, ids(&doc, forms, ":-webkit-autofill")); found };
    let nodes = ["a", "b", "c"].map(|id| node(&doc, id));
    for node in nodes { forms.fill(node, "name").unwrap(); }
    assert_eq!(filled(&forms), "a b c");
    // The same text again is no change.
    forms.script_set_value(nodes[0], "name").unwrap();
    forms.script_set_value(nodes[1], "other").unwrap();
    forms.controls.get_mut(&nodes[2]).unwrap().insert("s");
    assert_eq!(filled(&forms), "a");
    let mut budget = usize::MAX;
    for wrong in [":autofill()", ":user-valid(a)", ":-webkit-user-valid"] { assert!(super::super::query_all(&doc, wrong, &nodes, None, &mut budget).is_err(), "{wrong}"); }
    assert_eq!(ids(&doc, &forms, ":user-valid"), "");
}

#[test]
fn the_print_follows_each_state_and_nothing_else() {
    let (doc, mut forms) = page("<input id=a><input id=b type=checkbox><select id=c><option>1<option>2</select>");
    let none = HashSet::new();
    let first = print(&forms, &none);
    assert_eq!(first, print(&forms, &none));
    let mut seen = vec![first, print(&forms, &HashSet::from([node(&doc, "a")]))];
    forms.controls.get_mut(&node(&doc, "a")).unwrap().value.insert("z", 100);
    seen.push(print(&forms, &none));
    forms.controls.get_mut(&node(&doc, "b")).unwrap().indeterminate = true;
    seen.push(print(&forms, &none));
    forms.toggle(node(&doc, "b"));
    seen.push(print(&forms, &none));
    forms.select_option(node(&doc, "c"), 1).unwrap();
    seen.push(print(&forms, &none));
    forms.show_validity(node(&doc, "a"));
    seen.push(print(&forms, &none));
    forms.controls.get_mut(&node(&doc, "a")).unwrap().user.filled = true;
    seen.push(print(&forms, &none));
    let count = seen.len();
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), count);
    // Only styles that ask for a state are bound to it.
    let follows = |source: &str| {
        let doc = crate::html::parse(&format!("<!doctype html><style>{source}</style><input>"));
        let forms = Forms::new(&doc);
        let live = Live::new(&doc, &forms, no_messages);
        super::super::compute_with_state(&doc, &HashMap::new(), Some(&live));
        live.followed().is_some()
    };
    for (source, expected) in [("input:invalid{color:red}", true), ("input:checked{color:red}", false), ("p:invalid{color:red}", false), ("input:user-invalid{color:red}", true), ("input:autofill{color:red}", true), ("input:hover{color:red}", false), ("option:checked{color:red}", false)] {
        assert_eq!(follows(source), expected, "{source}");
    }
}
