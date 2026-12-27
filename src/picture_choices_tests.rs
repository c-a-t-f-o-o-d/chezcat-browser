use super::*;

const PAGE: &str = "<picture><source media='(min-width:700px)' srcset='/wide 2x'><img src=/plain></picture><img src=/fixed><img srcset='/one 100w' sizes=50vw>";

fn window(width: i32) -> Environment { Environment::of_window(width, 500, 1.0) }

fn opened() -> (Document, Choices, Location) {
    let mut choices = Choices::default();
    choices.begin(window(600));
    let home = crate::navigation::address("https://example.test/a/page", &Location::home()).unwrap();
    (crate::html::parse(&format!("<!doctype html><body>{PAGE}")), choices, home)
}

/// The orders as their number, file, density and whether the file is shown.
fn orders(doc: &Document, choices: &Choices, base: &Location) -> Vec<(u64, String, f64, bool)> {
    choices.orders(doc, base).into_iter().map(|order| (order.number, order.source, order.density, order.same_file)).collect()
}

fn image(doc: &Document, nth: usize) -> usize { (0..doc.nodes.len()).filter(|&node| crate::html::html_name(&doc.nodes[node]) == "img").nth(nth).unwrap() }

#[test]
fn only_a_different_choice_is_an_order() {
    let (doc, mut choices, base) = opened();
    choices.follow(&doc, window(600), |_| true, |_| true).unwrap();
    assert_eq!(orders(&doc, &choices, &base), []);
    choices.follow(&doc, window(800), |_| true, |_| true).unwrap();
    let wide = |number| (number, "https://example.test/wide".to_owned(), 2.0, false);
    assert_eq!(orders(&doc, &choices, &base), [wide(1), (2, "https://example.test/one".to_owned(), 0.25, true)]);
    // The wider window needs another density of one file only.
    choices.follow(&doc, window(1000), |_| true, |_| true).unwrap();
    assert_eq!(orders(&doc, &choices, &base), [wide(1), (3, "https://example.test/one".to_owned(), 0.2, true)]);
    // Back to what is shown, nothing is missing.
    choices.follow(&doc, window(600), |_| true, |_| true).unwrap();
    assert_eq!(orders(&doc, &choices, &base), []);
    assert!(!choices.settle(image(&doc, 0), 1, true));
}

#[test]
fn a_picture_takes_the_answer_to_its_last_order_once() {
    let (doc, mut choices, _) = opened();
    let node = image(&doc, 0);
    choices.follow(&doc, window(800), |other| other == node, |_| true).unwrap();
    assert!(choices.waits(node) && !choices.shows(node, 1));
    assert!(!choices.settle(node, 7, true) && choices.settle(node, 1, true) && !choices.settle(node, 1, true));
    assert!(!choices.waits(node) && choices.shows(node, 1));
    choices.forget(node);
    assert!(!choices.shows(node, 1));
}

#[test]
fn a_failed_or_abandoned_file_waits_for_another_choice() {
    for stopped in [false, true] {
        let (doc, mut choices, base) = opened();
        let node = image(&doc, 0);
        choices.follow(&doc, window(800), |other| other == node, |_| true).unwrap();
        if stopped { choices.abandon(); } else { assert!(choices.settle(node, 1, false)); }
        assert!(!choices.waits(node));
        for (width, expected) in [(900, vec![]), (600, vec![]), (800, vec![2])] {
            choices.follow(&doc, window(width), |other| other == node, |_| true).unwrap();
            assert_eq!(orders(&doc, &choices, &base).iter().map(|order| order.0).collect::<Vec<_>>(), expected, "{stopped} {width}");
        }
    }
}

#[test]
fn a_file_that_is_still_loading_is_not_taken_for_the_shown_one() {
    let (doc, mut choices, base) = opened();
    choices.follow(&doc, window(800), |_| true, |_| false).unwrap();
    assert!(orders(&doc, &choices, &base).iter().all(|order| !order.3));
}

#[test]
fn a_page_that_has_used_its_orders_says_so_and_keeps_its_pictures() {
    let (doc, mut choices, base) = opened();
    choices.spend_orders();
    let error = choices.follow(&doc, window(800), |_| true, |_| true).unwrap_err();
    assert!(error.contains("4096 files"), "{error}");
    assert_eq!(orders(&doc, &choices, &base), []);
}
