//! Both ends of a line, without a process between them.
use super::*;
use crate::wire::{once, Input, Output, Pick};

#[derive(Debug, PartialEq)]
struct Film { frames: Vec<u8> }
once!(Film { frames });
#[derive(Debug, PartialEq)]
struct Show { title: u8, film: Arc<Film>, again: Arc<Film> }
once!(Show { title, film, again });

fn film(length: u8) -> Arc<Film> { Arc::new(Film { frames: vec![7; usize::from(length)] }) }

/// An order that comes to the page, and what it reads.
fn order<T: Wire>(window: &Arc<Half>, page: &Arc<Half>, number: u64, value: &T) -> (usize, Result<T, Broken>) {
    let mut out = Output::on(On::order(window, number));
    value.write(&mut out);
    out.settle();
    (out.len(), T::read(&mut Input::on(On::order(page, number), &out)))
}
fn result<T: Wire>(window: &Arc<Half>, page: &Arc<Half>, number: u64, value: &T) -> Result<T, Broken> {
    let mut out = Output::on(On::result(page, number));
    value.write(&mut out);
    out.settle();
    T::read(&mut Input::on(On::result(window, number), &out))
}
fn same<T>(one: &Result<Arc<T>, Broken>, other: &Arc<T>) -> bool { one.as_ref().is_ok_and(|one| Arc::ptr_eq(one, other)) }

#[test]
fn the_window_names_what_the_page_got_or_gave() {
    let (window, page) = (Half::window(), Half::page());
    let own = film(40);
    let (first, copy) = order(&window, &page, 1, &own);
    let copy = copy.unwrap();
    assert!(first > 40 && copy == own && !Arc::ptr_eq(&copy, &own));
    let (named, known) = order(&window, &page, 2, &own);
    assert!(named < 20 && same(&known, &copy));
    // The page gives one, and the window names it.
    let given = film(50);
    let came = result(&window, &page, 2, &given).unwrap();
    let (named, known) = order(&window, &page, 3, &came);
    assert!(named < 20 && came == given && same(&known, &given));
    // The page keeps both without any other owner.
    drop((copy, given, known));
    assert_eq!(order(&window, &page, 4, &own).1.unwrap(), own);
    assert_eq!(order(&window, &page, 5, &came).1.unwrap(), came);
    // Another process knows neither.
    assert!(order(&Half::window(), &Half::page(), 1, &own).0 == first);
}

#[test]
fn the_page_lets_go_when_the_window_has_a_value_no_more() {
    let (window, page) = (Half::window(), Half::page());
    let (one, two) = (film(1), film(2));
    order(&window, &page, 1, &one).1.unwrap();
    order(&window, &page, 2, &two).1.unwrap();
    let came = result(&window, &page, 2, &film(3)).unwrap();
    assert_eq!((window.gone(), page.count()), (None, 3));
    drop(two);
    let gone = window.gone().unwrap();
    assert_eq!(gone, Gone { values: vec![Name { result: false, message: 2, place: 1 }], results: vec![] });
    assert_eq!(window.gone(), None, "it says so once");
    page.let_go(&gone);
    assert_eq!((window.count(), page.count()), (2, 2));
    assert!(order(&window, &page, 3, &one).0 < 20 && order(&window, &page, 4, &came).0 < 20);
    // Nobody read these results. An order with the number of one stays.
    for number in [1, 7] { let mut out = Output::on(On::result(&page, number)); film(4).write(&mut out); out.settle(); window.unread(number); }
    assert_eq!(page.count(), 4);
    page.let_go(&window.gone().unwrap());
    assert_eq!(page.count(), 2);
    assert!(order(&window, &page, 5, &one).1.is_ok());
    drop((one, came));
    page.let_go(&window.gone().unwrap());
    assert_eq!((window.count(), page.count(), window.table().places.len()), (0, 0, 0));
}

#[test]
fn a_message_that_never_went_brings_nothing() {
    let (window, page) = (Half::window(), Half::page());
    let own = film(30);
    let mut lost = Output::on(On::order(&window, 1));
    own.write(&mut lost);
    drop(lost);
    let (length, copy) = order(&window, &page, 2, &own);
    assert!(length > 30 && copy.unwrap() == own);
    // Two messages that bring it at the same time do not wait for each other.
    let other = film(31);
    let [one, two] = [3, 4].map(|number| { let mut out = Output::on(On::order(&window, number)); other.write(&mut out); out });
    for out in [&two, &one] { assert!(out.len() > 31); out.settle(); }
    for (number, out) in [(4, &two), (3, &one)] { <Arc<Film>>::read(&mut Input::on(On::order(&page, number), out)).unwrap(); }
    assert_eq!(order(&window, &page, 5, &other).1.unwrap(), other);
    drop((own, other, one, two));
    page.let_go(&window.gone().unwrap());
    assert_eq!((window.count(), page.count()), (0, 0));
}

#[test]
fn values_inside_of_a_value_have_names_of_their_own() {
    let (window, page) = (Half::window(), Half::page());
    let inner = film(60);
    let show = Arc::new(Show { title: 1, film: inner.clone(), again: inner.clone() });
    let (length, copy) = order(&window, &page, 1, &show);
    let copy = copy.unwrap();
    // The second one is the first one again.
    assert!(length < 120 && copy == show);
    let (named, known) = order(&window, &page, 2, &inner);
    assert!(named < 20 && same(&known, &copy.film));
    assert!(same(&order(&window, &page, 3, &show).1, &copy));
    // The page brings a value as often as it stands in a result.
    let came = result(&window, &page, 3, &copy).unwrap();
    assert!(came == show && order(&window, &page, 4, &came.again).0 < 20);
}

#[test]
fn a_name_that_means_nothing_is_refused() {
    let (window, page) = (Half::window(), Half::page());
    let own = film(9);
    order(&window, &page, 1, &own).1.unwrap();
    let read = |half: &Arc<Half>, bytes: &[u8]| <Arc<Film>>::read(&mut Input::on(On::order(half, 2), bytes)).err();
    let mut named = Output::on(On::order(&window, 2));
    own.write(&mut named);
    assert_eq!(read(&page, &named), None);
    // The page process cannot name anything, not even what the window has.
    assert_eq!(read(&window, &named), Some(Broken::Value));
    assert_eq!(<Arc<Show>>::read(&mut Input::on(On::order(&page, 2), &named)).err(), Some(Broken::Value));
    assert_eq!(<Arc<Film>>::read(&mut Input::new(&named)).err(), Some(Broken::Value));
    for at in [1, 2, 10] {
        let mut wrong = named.to_vec();
        wrong[at] ^= 1;
        assert_eq!(read(&page, &wrong), Some(Broken::Value), "{at}");
    }
    // A place that is not the next one.
    let mut brought = Output::on(On::order(&Half::window(), 2));
    own.write(&mut brought);
    assert_eq!((brought[0], brought[1]), (0, 1));
    for place in [2, 200] { let mut wrong = brought.to_vec(); wrong[1] = place; assert_eq!(read(&page, &wrong), Some(Broken::Value)); }
    // Without a line there is no place at all.
    assert_eq!(<Arc<Film>>::read(&mut Input::new(&brought)).err(), Some(Broken::Value));
}

#[test]
fn what_has_gone_survives_as_bytes() {
    let mut pick = Pick::default();
    for _ in 0..20 { crate::wire::check(&Gone::any(&mut pick), Wire::write, Wire::read); }
}
