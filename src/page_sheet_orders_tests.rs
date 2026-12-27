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
        node: 0, source: source.into(), label: "sheet orders".into(),
    }]);
    assert_eq!(outcome.errors, 0, "{}", page.report());
    (doc, forms, page)
}

const ADD: &str = "
function add(name) {
    var link = document.createElement('link');
    link.rel = 'stylesheet';
    link.href = '/' + name + '.css';
    link.onload = function () { document.title += ' ' + name; };
    document.head.appendChild(link);
    return link;
}
";

fn run(doc: &mut Document, forms: &mut Forms, page: &mut Page, source: &str) {
    let outcome = page.console_eval(doc, forms, source);
    assert_eq!(outcome.errors, 0, "{}", page.report());
}

fn waiting(page: &Page) -> (usize, usize, usize) {
    let sheets = &page.state.stylesheets;
    (sheets.asked.len(), sheets.in_flight, sheets.pending_storage.load(Ordering::Acquire))
}

#[test]
fn a_sheet_is_asked_for_as_facts_and_stays_charged_until_its_answer() {
    let (mut doc, mut forms, mut page) = page(&format!("{ADD} var one = add('one'), two = add('two'); two.nonce = 'later';"));
    let orders = page.take_sheet_orders();
    assert_eq!(orders.iter().map(|order| order.target.display()).collect::<Vec<_>>(),
        ["https://example.test/one.css", "https://example.test/two.css"]);
    assert!(orders.iter().all(|order| order.error.is_none() && order.origin.display() == "https://example.test/page"));
    assert!(orders.iter().all(|order| order.payload_bytes() > 2 * "example.test".len()));
    assert_ne!(orders[0].number, orders[1].number);
    assert!(page.take_sheet_orders().is_empty());
    let (asked, in_flight, charged) = waiting(&page);
    assert_eq!((asked, in_flight), (2, 2));
    assert!(charged > 2 * size_of::<StylesheetRequest>());

    assert!(page.answered_sheet(orders[1].number + 1).is_none(), "nobody asked for this number");
    let mut styles = HashMap::new();
    let first = page.answered_sheet(orders[0].number).unwrap();
    page.complete_dynamic_stylesheet(&mut doc, &mut forms, &mut styles, &first, Ok("p { color: red }".into()));
    drop(first);
    assert_eq!(doc.title, "Start one", "{}", page.report());
    assert!(page.answered_sheet(orders[0].number).is_none(), "an answer counts once");
    let (asked, in_flight, left) = waiting(&page);
    assert_eq!((asked, in_flight), (1, 1));
    assert!(0 < left && left < charged);
}

#[test]
fn a_replaced_sheet_is_stopped_by_number_and_its_answer_is_still_counted() {
    let (mut doc, mut forms, mut page) = page(&format!("{ADD} var link = add('one');"));
    let transfers = page.transfers().window();
    let first = page.take_sheet_orders().pop_front().unwrap();
    let flag = transfers.stop_of(first.number);
    run(&mut doc, &mut forms, &mut page, "link.href = '/two.css';");
    assert!(flag.load(Ordering::Acquire), "the window is told at once");
    let second = page.take_sheet_orders().pop_front().unwrap();
    let flag = transfers.stop_of(second.number);
    assert_eq!(waiting(&page).0, 2);

    let mut styles = HashMap::new();
    for (order, title, left) in [(&first, "Start", 1), (&second, "Start one", 0)] {
        let request = page.answered_sheet(order.number).unwrap();
        page.complete_dynamic_stylesheet(&mut doc, &mut forms, &mut styles, &request, Ok("p { color: red }".into()));
        drop(request);
        assert_eq!(doc.title, title, "{}", page.report());
        assert_eq!((waiting(&page).0, waiting(&page).1), (left, left));
    }
    assert_eq!(waiting(&page), (0, 0, 0));
    assert!(!flag.load(Ordering::Acquire));

    // A link that goes away stops its request, and so does the end of all
    // requests, after which no answer is waited for.
    run(&mut doc, &mut forms, &mut page, "var gone = add('gone'); add('kept');");
    let orders = page.take_sheet_orders();
    let flags = [transfers.stop_of(orders[0].number), transfers.stop_of(orders[1].number)];
    let stopped = || flags.each_ref().map(|flag| flag.load(Ordering::Acquire));
    run(&mut doc, &mut forms, &mut page, "gone.remove();");
    assert_eq!(stopped(), [true, false]);
    page.clear_stylesheet_requests();
    assert_eq!(stopped(), [true, true]);
    assert_eq!(waiting(&page), (0, 0, 0));
    assert!(orders.iter().all(|order| page.answered_sheet(order.number).is_none()));
}
