use super::*;

#[test]
fn a_stop_reaches_the_signal_of_its_number_only() {
    let stops = Stops::default();
    let first = stops.document(4);
    assert!(stops.document(4).same_document_generation(&first));
    stops.send(Stop::Document(3));
    stops.send(Stop::Command(4));
    assert!(!first.is_cancelled() && !stops.document_stopped(4));
    stops.send(Stop::Document(4));
    assert!(first.is_cancelled() && stops.document_stopped(4) && stops.document(4).is_cancelled());
}

#[test]
fn a_stop_that_comes_before_its_command_still_counts() {
    let stops = Stops::default();
    stops.send(Stop::Command(9));
    stops.send(Stop::Command(9));
    assert!(!stops.command(8).is_cancelled());
    assert!(stops.command(9).is_cancelled());
    assert!(!stops.command(10).is_cancelled());
    stops.send(Stop::Document(7));
    assert!(stops.document_stopped(7) && !stops.document_stopped(8));
    assert!(stops.document(7).is_cancelled());
}

#[test]
fn a_new_number_ends_the_one_before_it_and_forgets_old_stops() {
    let stops = Stops::default();
    let old = stops.document(1);
    for generation in [2, 3, 6] { stops.send(Stop::Document(generation)); }
    let new = stops.document(5);
    assert!(old.is_cancelled() && !new.is_cancelled());
    assert!(stops.document(1).is_cancelled() && stops.document_stopped(1));
    // The end of an older number does not touch the current one.
    stops.send(Stop::Document(1));
    assert!(!new.is_cancelled());
    assert_eq!(open(&stops.documents).early, [6]);
    assert!(stops.document(6).is_cancelled());
}

#[test]
fn a_stop_of_turns_leaves_later_turns_and_the_document() {
    let stops = Stops::default();
    let document = stops.document(1);
    let (first, second) = (stops.turn(&document, 3), stops.turn(&document, 4));
    stops.run(3);
    stops.send(Stop::Turns(stops.running()));
    stops.send(Stop::Turns(1));
    assert!(first.is_cancelled() && !second.is_cancelled() && !document.is_cancelled());
    stops.send(Stop::Paints(4));
    stops.send(Stop::Paints(2));
    assert!(stops.paint_is_obsolete(4) && !stops.paint_is_obsolete(5) && !second.is_cancelled());
    stops.send(Stop::Document(1));
    assert!(second.is_cancelled());
}
