use super::*;

#[test]
fn a_stop_reaches_the_signal_of_its_number_only() {
    let (window, stops) = Stops::line();
    let first = stops.document(4);
    assert!(stops.document(4).same_document_generation(&first));
    window.send(Stop::Document(3));
    window.send(Stop::Command(4));
    assert!(!first.is_cancelled() && !stops.document_stopped(4));
    window.send(Stop::Document(4));
    assert!(first.is_cancelled() && stops.document_stopped(4) && stops.document(4).is_cancelled());
}

#[test]
fn a_stop_that_comes_before_its_command_still_counts() {
    let (window, stops) = Stops::line();
    window.send(Stop::Command(9));
    window.send(Stop::Command(9));
    assert!(!stops.command(8).is_cancelled());
    assert!(stops.command(9).is_cancelled());
    assert!(!stops.command(10).is_cancelled());
    window.send(Stop::Document(7));
    assert!(stops.document_stopped(7) && !stops.document_stopped(8));
    assert!(stops.document(7).is_cancelled());
}

#[test]
fn a_new_number_ends_the_one_before_it_and_forgets_old_stops() {
    let (window, stops) = Stops::line();
    let old = stops.document(1);
    for generation in [2, 3, 6] { window.send(Stop::Document(generation)); }
    let new = stops.document(5);
    assert!(old.is_cancelled() && !new.is_cancelled());
    assert!(stops.document(1).is_cancelled() && stops.document_stopped(1));
    // The end of an older number does not touch the current one.
    window.send(Stop::Document(1));
    assert!(!new.is_cancelled());
    assert_eq!(held(&stops.documents).early, [6]);
    assert!(stops.document(6).is_cancelled());
}

#[test]
fn a_stop_of_turns_leaves_later_turns_and_the_document() {
    let (window, stops) = Stops::line();
    let document = stops.document(1);
    let (first, second) = (stops.turn(&document, 3), stops.turn(&document, 4));
    stops.run(3, 3);
    window.send(Stop::Running(2));
    assert!(stops.runs_on() && !first.is_cancelled(), "the turn is newer than the stop");
    window.send(Stop::Running(9));
    assert!(!stops.runs_on());
    // A stop that comes between two turns reaches neither.
    stops.rest();
    window.send(Stop::Running(9));
    stops.run(4, 9);
    assert!(stops.runs_on());
    assert!(first.is_cancelled() && !second.is_cancelled() && !document.is_cancelled());
    window.send(Stop::Paints(4));
    window.send(Stop::Paints(2));
    assert!(stops.paint_is_obsolete(4) && !stops.paint_is_obsolete(5) && !second.is_cancelled());
    window.send(Stop::Document(1));
    assert!(second.is_cancelled());
}

#[test]
fn a_withdrawn_fill_stays_withdrawn_and_a_later_one_is_allowed() {
    let (window, stops) = Stops::line();
    assert!(stops.fill_is_allowed(1) && stops.fill_is_allowed(2));
    window.send(Stop::Fills(1));
    assert!(!stops.fill_is_allowed(1) && stops.fill_is_allowed(2));
    window.send(Stop::Fills(2));
    window.send(Stop::Fills(1));
    assert!(!stops.fill_is_allowed(2) && stops.views_left() == 0);
}

#[test]
fn a_view_that_the_window_has_left_never_comes_back() {
    let (window, stops) = Stops::line();
    assert_eq!(stops.views_left(), 0);
    window.send(Stop::Views(5));
    window.send(Stop::Views(3));
    assert_eq!(stops.views_left(), 5);
    assert!(!stops.paint_is_obsolete(1), "a view is no repaint");
}
