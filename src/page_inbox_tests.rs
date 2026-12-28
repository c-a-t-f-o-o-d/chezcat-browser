use super::*;
use std::sync::mpsc;

/// Numbers above 100 add to what waits. Each one tells when it goes.
struct Note(u64, mpsc::Sender<u64>);

impl Message for Note {
    fn meet(self, mut waiting: Self) -> (Self, Option<Self>) {
        if self.0 <= 100 { return (self, Some(waiting)); }
        waiting.0 += self.0;
        (waiting, None)
    }
    fn across(self, _: Side) -> Self { self }
}

impl Drop for Note {
    fn drop(&mut self) { let _ = self.1.send(self.0); }
}

#[test]
fn the_receiver_takes_the_newest_message_once() {
    let (gone, seen) = mpsc::channel();
    let (sender, inbox) = line(Side::TEST);
    assert!(inbox.take().is_none());
    for number in [1, 2, 3] { sender.send(Note(number, gone.clone())); }
    assert_eq!(seen.try_iter().collect::<Vec<_>>(), [1, 2], "what nobody will read goes at once");
    assert_eq!(inbox.take().unwrap().0, 3);
    assert!(inbox.take().is_none());
}

#[test]
fn a_message_can_change_the_one_that_waits() {
    let (gone, _seen) = mpsc::channel();
    let (sender, inbox) = line(Side::TEST);
    sender.send(Note(5, gone.clone()));
    sender.send(Note(200, gone.clone()));
    sender.send(Note(300, gone.clone()));
    assert_eq!(inbox.take().unwrap().0, 505);
    // Nothing waits any more, so the change comes alone.
    sender.send(Note(200, gone));
    assert_eq!(inbox.take().unwrap().0, 200);
}

#[test]
fn both_ends_work_after_the_other_one_has_gone() {
    let (gone, seen) = mpsc::channel();
    let (sender, inbox) = line(Side::TEST);
    sender.send(Note(7, gone.clone()));
    drop(sender);
    assert_eq!(inbox.take().unwrap().0, 7);
    let (sender, inbox) = line(Side::TEST);
    drop(inbox);
    sender.send(Note(8, gone));
    drop(sender);
    assert_eq!(seen.try_iter().collect::<Vec<_>>(), [7, 8], "a message without a receiver goes with its line");
}
