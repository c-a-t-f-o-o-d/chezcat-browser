use super::*;

fn page(source: &str) -> (Document, Forms, Page) {
    let mut doc = crate::html::parse("<!doctype html><title>Start</title><body>");
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::with_limits(crate::javascript::limits::BROWSER);
    let address = crate::navigation::address("https://example.test/page", &crate::navigation::Location::home()).unwrap();
    page.set_location(&address);
    page.set_resource_base(&address);
    let outcome = page.start(&mut doc, &mut forms, &[Script {
        node: 0, source: source.into(), label: "script orders".into(),
    }]);
    assert_eq!(outcome.errors, 0, "{}", page.report());
    (doc, forms, page)
}

const ADD: &str = "
var trace = '';
function add(name, ordered) {
    var script = document.createElement('script');
    if (ordered) script.async = false;
    script.src = '/' + name + '.js';
    script.onload = function () { trace += ' ' + name + '-load'; };
    script.onerror = function () { trace += ' ' + name + '-error'; };
    document.body.appendChild(script);
    return script;
}
";

fn answer(order: &ScriptOrder, source: &str) -> Result<Script, String> {
    Ok(Script { node: order.node, source: source.into(), label: "answer".into() })
}

fn check(doc: &mut Document, forms: &mut Forms, page: &mut Page, source: &str) {
    let outcome = page.console_eval(doc, forms, source);
    assert_eq!(outcome.errors, 0, "{}", page.report());
}

#[test]
fn added_scripts_are_answered_by_number_and_only_once() {
    let (mut doc, mut forms, mut page) = page(&format!("{ADD}
var one = add('one'), two = add('two');
two.setAttribute('nonce', 'later');
"));
    let orders = page.take_script_orders();
    assert_eq!(orders.iter().map(|order| order.target.display()).collect::<Vec<_>>(),
        ["https://example.test/one.js", "https://example.test/two.js"]);
    assert_ne!(orders[0].number, orders[1].number);
    assert!(orders.iter().all(|order| order.error.is_none() && order.origin.display() == "https://example.test/page"));
    assert_eq!(orders[1].nonce, None, "the facts are those of the moment when the script was added");
    assert!(page.take_script_orders().is_empty());
    assert_eq!((page.state.dynamic.asked.len(), page.state.dynamic.in_flight), (2, 2));

    let unknown = orders[1].number + 1;
    page.complete_script_order(&mut doc, &mut forms, unknown, answer(&orders[0], "trace += ' unknown';"));
    assert_eq!((page.state.dynamic.asked.len(), page.state.dynamic.in_flight), (2, 2));
    let outcome = page.complete_script_order(&mut doc, &mut forms, orders[1].number,
        answer(&orders[1], "if (document.currentScript !== two) throw 'element'; trace += ' two';"));
    assert_eq!(outcome.errors, 0, "{}", page.report());
    page.complete_script_order(&mut doc, &mut forms, orders[1].number, answer(&orders[1], "trace += ' again';"));
    assert_eq!((page.state.dynamic.asked.len(), page.state.dynamic.in_flight), (1, 1));
    page.complete_script_order(&mut doc, &mut forms, orders[0].number, Err("no such file".into()));
    assert_eq!((page.state.dynamic.asked.len(), page.state.dynamic.in_flight), (0, 0));
    check(&mut doc, &mut forms, &mut page, "if (trace !== ' two two-load one-error') throw trace;");
}

#[test]
fn the_page_counts_a_request_until_its_answer_and_the_window_holds_no_charge() {
    let (mut doc, mut forms, mut page) = page(ADD);
    // The list of started scripts has its size before the counting starts.
    check(&mut doc, &mut forms, &mut page, "add('first');");
    let first = page.take_script_orders();
    page.complete_script_order(&mut doc, &mut forms, first[0].number, answer(&first[0], ""));
    let used = page.state.dynamic.pending.used.clone();
    let before = used.load(Ordering::Acquire);

    check(&mut doc, &mut forms, &mut page, "add('second'); add('third');");
    let orders = page.take_script_orders();
    let both = used.load(Ordering::Acquire);
    let copies = orders.clone();
    drop(copies);
    assert_eq!(used.load(Ordering::Acquire), both, "a copy of the window changes no count of the page");
    page.complete_script_order(&mut doc, &mut forms, orders[0].number, answer(&orders[0], ""));
    let one = used.load(Ordering::Acquire);
    assert!(before < one && one < both, "{before} {one} {both}");
    page.complete_script_order(&mut doc, &mut forms, orders[1].number, Err("gone".into()));
    assert_eq!(used.load(Ordering::Acquire), before, "the orders of the window are still there");
    assert_eq!(orders.len(), 2);
}

#[test]
fn a_number_that_was_given_up_is_not_used_again() {
    let (mut doc, mut forms, mut page) = page(&format!("{ADD} add('old', true); add('older');"));
    let old = page.take_script_orders();
    page.clear_host_requests();
    assert_eq!((page.state.dynamic.asked.len(), page.state.dynamic.in_flight), (0, 0));
    check(&mut doc, &mut forms, &mut page, "add('fresh', true);");
    let fresh = page.take_script_orders();
    assert!(old.iter().all(|order| order.number < fresh[0].number));
    for order in &old {
        page.complete_script_order(&mut doc, &mut forms, order.number, answer(order, "trace += ' stale';"));
    }
    assert_eq!((page.state.dynamic.asked.len(), page.state.dynamic.in_flight), (1, 1));
    page.complete_script_order(&mut doc, &mut forms, fresh[0].number, answer(&fresh[0], "trace += ' fresh';"));
    check(&mut doc, &mut forms, &mut page, "if (trace !== ' fresh fresh-load') throw trace;");
}

#[test]
fn an_answer_that_the_page_cannot_keep_is_reported_in_its_turn() {
    let (mut doc, mut forms, mut page) = page(&format!("{ADD} add('one', true); add('two', true); add('three', true);"));
    let orders = page.take_script_orders();
    let two = answer(&orders[1], "trace += ' two';");
    page.state.limits.capacity.script_storage_bytes = two.as_ref().unwrap().payload_bytes();
    page.complete_script_order(&mut doc, &mut forms, orders[1].number, two);
    page.complete_script_order(&mut doc, &mut forms, orders[2].number, answer(&orders[2], "trace += ' three';"));
    assert_eq!(page.state.dynamic.in_flight, 3);
    let outcome = page.complete_script_order(&mut doc, &mut forms, orders[0].number, answer(&orders[0], "trace = ' ';"));
    assert_eq!(outcome.errors, 1, "{}", page.report());
    assert!(page.report().contains("Ordered script completion storage exhausted."), "{}", page.report());
    assert_eq!(page.state.dynamic.answers.load(Ordering::Acquire), 0);
    check(&mut doc, &mut forms, &mut page, "if (trace !== '  one-load two two-load three-error') throw trace;");
}

#[test]
fn an_order_counts_the_text_that_it_owns() {
    let (_, _, mut page) = page(&format!("{ADD} add('short'); add('a-much-longer-name-of-a-file');"));
    let orders = page.take_script_orders();
    let [short, long] = [0, 1].map(|index: usize| orders[index].payload_bytes());
    assert!(short >= "https://example.test/short.js".len(), "{short}");
    assert!(long > short, "{short} {long}");
    let mut noted = orders[0].clone();
    noted.error = Some("x".repeat(100));
    noted.integrity = Some("y".repeat(10));
    assert!(noted.payload_bytes() >= short + 110);
}
