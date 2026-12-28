//! Both ends of a line, with the queue of the page behind one of them.
use super::*;

fn scope() -> Scope { Scope { node: 7, film: Film::new() } }
fn pause() -> Control { Control::Pause { issued: Instant::now(), position: Duration::from_millis(750) } }
fn seek(seconds: f64) -> Control { Control::Seek { seconds } }

fn ends(limit: usize) -> (PageTasks, WindowTasks) {
    let line = Tasks::new(limit);
    (PageTasks::open(line.clone(), limit, None), WindowTasks::of(line))
}

fn next_id(page: &PageTasks) -> u64 { page.0.borrow().next }
fn ids(page: &PageTasks) -> Vec<u64> { std::iter::from_fn(|| page.take_task()).map(|(id, ..)| id).collect() }
fn events(page: &PageTasks) -> Vec<Task> { std::iter::from_fn(|| page.take_task()).map(|(.., task)| task).collect() }

#[test]
fn every_message_of_a_player_crosses_as_bytes() {
    use crate::wire::{check, Pick, Wire};
    let mut pick = Pick::default();
    loop {
        for _ in 0..50 {
            check(&Order::any(&mut pick), Order::write, Order::read);
            check(&Note::any(&mut pick), Note::write, Note::read);
        }
        if pick.unseen().is_empty() { break; }
    }
}

#[test]
fn every_event_of_a_player_has_a_word_that_crosses() {
    for name in ["loadstart", "abort", "error", "loadedmetadata", "durationchange", "loadeddata", "canplay", "canplaythrough", "play",
        "playing", "waiting", "pause", "seeking", "seeked", "timeupdate", "ended", "emptied"] {
        assert!(crate::scripting::media_event_name(name));
        assert_eq!(crate::wire::across(name), name);
    }
}

#[test]
fn events_of_the_window_and_tasks_of_the_page_keep_the_order_in_which_they_came() {
    let (page, window) = ends(8);
    let s = scope();
    window.enqueue(s, "playing").unwrap();
    assert_eq!(page.enqueue(s, Some(pause()), Some(Task::Pause)).unwrap(), 2, "the event of the window was first");
    window.enqueue(s, "timeupdate").unwrap();
    page.enqueue(s, None, Some(Task::Single("waiting"))).unwrap();
    assert_eq!(page.take_task().unwrap().2, Task::Single("playing"));
    assert!(page.take_task().is_none(), "the window has not paused yet");
    assert_eq!(window.take_control().map(|(id, owner, _)| (id, owner)), Some((2, s)));
    assert_eq!(events(&page), [Task::Pause, Task::Single("timeupdate"), Task::Single("waiting")]);
}

#[test]
fn the_window_knows_what_the_page_has_not_read_or_delivered() {
    let (page, window) = ends(8);
    let s = scope();
    assert!(!window.has_pending() && !window.unread());
    window.enqueue(s, "play").unwrap();
    assert!(window.has_pending() && window.unread());
    assert_eq!(window.count_tasks(), 1);
    assert_eq!(page.count_tasks(), 1);
    assert!(window.has_pending() && !window.unread(), "read, but not delivered");
    assert_eq!(window.count_tasks(), 1);
    assert!(page.take_task().is_some());
    assert!(!window.has_pending());
    // A seek has no task. It leaves once the page has heard that it is done.
    page.enqueue(s, Some(seek(1.)), None).unwrap();
    assert_eq!((window.has_pending(), window.count_tasks()), (true, 0));
    window.take_control().unwrap();
    assert!(window.unread());
    assert!(!page.has_pending() && !window.has_pending() && !window.unread());
}

#[test]
fn both_sides_count_against_one_limit() {
    let (page, window) = ends(2);
    let s = scope();
    window.enqueue(s, "play").unwrap();
    page.enqueue(s, None, Some(Task::Single("waiting"))).unwrap();
    assert!(window.enqueue(s, "timeupdate").unwrap_err().contains("allowance"));
    assert!(page.enqueue(s, None, Some(Task::Single("refused"))).unwrap_err().contains("allowance"));
    page.set_limit(3);
    window.enqueue(s, "timeupdate").unwrap();
    assert!(window.enqueue(s, "refused").is_err(), "an unread event counts too");
    assert_eq!(page.take_task().unwrap().2, Task::Single("play"));
    window.enqueue(s, "seeked").unwrap();
    assert_eq!(events(&page), ["waiting", "timeupdate", "seeked"].map(Task::Single));
}

#[test]
fn a_film_that_the_page_ends_stops_the_threads_of_the_window_at_once() {
    let (page, window) = ends(8);
    let (old, new) = (scope(), scope());
    let source = window.source(old.film);
    let decoder = source.flag();
    assert_eq!(window.source(old.film), source);
    page.enqueue(old, Some(pause()), Some(Task::Pause)).unwrap();
    window.enqueue(old, "timeupdate").unwrap();
    page.retire(old.film);
    assert!(source.retired() && decoder.load(Ordering::Acquire));
    assert!(window.source(old.film).retired(), "a late look at a film that has ended");
    assert!(!window.source(new.film).retired());
    assert!(window.enqueue(old, "ended").unwrap_err().contains("retired"));
    assert!(window.take_control().is_none(), "nothing of the old film is done any more");
    assert!(!page.has_pending() && page.ended(old.film) && !page.ended(new.film));
    page.enqueue(new, Some(seek(1.)), None).unwrap();
    assert_eq!(window.take_control().unwrap().1, new);
}

#[test]
fn a_film_that_the_window_ends_has_ended_for_the_page() {
    let (page, window) = ends(8);
    let s = scope();
    let source = window.source(s.film);
    page.enqueue(s, Some(pause()), Some(Task::Pause)).unwrap();
    window.retire(s.film);
    assert!(source.retired() && window.take_control().is_none());
    assert!(page.ended(s.film) && !page.has_pending());
    assert!(page.enqueue(s, None, Some(Task::Pause)).unwrap_err().contains("retired"));
}

#[test]
fn a_failed_player_leaves_an_empty_queue_before_the_page_has_heard_of_it() {
    let (page, window) = ends(2);
    let s = scope();
    page.enqueue(s, Some(pause()), Some(Task::Pause)).unwrap();
    window.enqueue(s, "timeupdate").unwrap();
    window.cancel_source(s.film);
    assert!(!window.has_pending() && window.take_control().is_none());
    assert_eq!(window.count_tasks(), 0);
    window.enqueue(s, "error").unwrap();
    assert_eq!(events(&page), [Task::Single("error")]);
    assert!(!window.has_pending() && !window.unread() && !page.ended(s.film));
}

#[test]
fn a_control_that_the_page_takes_back_is_not_done() {
    let (page, window) = ends(8);
    let (a, b) = (scope(), scope());
    page.enqueue(a, Some(pause()), Some(Task::Pause)).unwrap();
    page.enqueue(b, Some(seek(2.)), None).unwrap();
    assert_eq!(page.cancel_source(a.film), 1);
    assert_eq!(window.take_control().unwrap().1, b);
    assert!(window.take_control().is_none() && !page.has_pending());
}

#[test]
fn an_older_line_of_a_document_does_not_bring_its_films_back() {
    let (page, _) = ends(4);
    let film = Film::new();
    page.retire(film);
    let line = Tasks::new(4);
    let next = PageTasks::open(line.clone(), 4, Some(&page));
    assert!(next.is_of(&line) && !page.is_of(&line));
    assert!(next.ended(film) && !next.ended(Film::new()));
}

#[test]
fn events_for_a_page_without_scripts_do_not_wait_for_anyone() {
    let window = WindowTasks::without_page(Side::TEST);
    let s = scope();
    for _ in 0..3 { window.enqueue(s, "timeupdate").unwrap(); }
    assert!(!window.has_pending() && !window.unread());
    let source = window.source(s.film);
    window.retire(s.film);
    assert!(source.retired() && window.enqueue(s, "ended").is_err());
}

#[test]
fn a_line_closes_with_its_last_end() {
    let (page, window) = ends(4);
    let number = window.line().number();
    drop(page);
    assert!(Tasks::is_open(number));
    drop(window);
    assert!(!Tasks::is_open(number));
}

#[test]
fn media_queue_admission_refuses_empty_retired_and_small_limit_without_ids() {
    let (q, window) = ends(0);
    let s = scope();
    assert!(q.enqueue(s, None, None).is_err());
    assert_eq!(next_id(&q), 0);
    q.retire(s.film);
    assert!(q.enqueue(s, Some(pause()), Some(Task::Pause)).is_err());
    assert_eq!(next_id(&q), 0);
    let s = scope();
    assert!(q.enqueue(s, Some(pause()), Some(Task::Pause)).is_err());
    assert_eq!(next_id(&q), 0);
    assert!(window.take_control().is_none(), "a refused control does not reach the window");
    q.set_limit(2);
    assert_eq!(q.enqueue(s, Some(pause()), Some(Task::Pause)).unwrap(), 1);
    assert_eq!(q.enqueue(s, None, Some(Task::Single("later"))).unwrap(), 2);
    assert!(q.enqueue(s, None, Some(Task::Single("refused"))).is_err());
    assert_eq!((next_id(&q), q.len()), (2, 2));
    assert!(q.take_task().is_none(), "front control must be physically applied first");
    assert_eq!(q.count_tasks(), 2);
    assert_eq!(window.take_control().map(|(id, owner, _)| (id, owner)), Some((1, s)));
    assert_eq!(events(&q), [Task::Pause, Task::Single("later")]);
    assert_eq!(q.enqueue(s, None, Some(Task::Single("recovered"))).unwrap(), 3);
}

#[test]
fn media_queue_identity_exhaustion_and_cancel_never_rewind() {
    let (q, window) = ends(4);
    let s = scope();
    q.0.borrow_mut().next = u64::MAX - 1;
    assert_eq!(q.enqueue(s, None, Some(Task::Single("last"))).unwrap(), u64::MAX);
    assert_eq!(q.cancel_source(s.film), 1);
    assert!(!q.has_pending());
    assert!(q.enqueue(s, Some(pause()), Some(Task::Pause)).is_err());
    assert_eq!(next_id(&q), u64::MAX);
    assert!(window.enqueue(s, "timeupdate").is_err(), "the window hears of it too");
    let (fresh, _) = ends(1);
    assert_eq!(fresh.enqueue(s, None, Some(Task::Single("fresh document"))).unwrap(), 1);
}

#[test]
fn media_queue_controls_cross_retained_tasks_and_taskless_fronts_are_pruned() {
    let (q, window) = ends(8);
    let s = scope();
    let older = q.enqueue(s, None, Some(Task::Single("older"))).unwrap();
    let first = q.enqueue(s, Some(seek(2.2)), None).unwrap();
    let paused = q.enqueue(s, Some(pause()), Some(Task::Pause)).unwrap();
    let later = q.enqueue(s, Some(seek(1.)), None).unwrap();
    let tail = q.enqueue(s, None, Some(Task::Single("tail"))).unwrap();
    let (_, _, issued, position, applied) = q.peek_pause().unwrap();
    assert!(!applied);
    assert_eq!(std::iter::from_fn(|| window.take_control()).map(|(id, ..)| id).collect::<Vec<_>>(), [first, paused, later]);
    assert_eq!(q.peek_pause().map(|v| (v.0, v.2, v.3, v.4)), Some((paused, issued, position, true)));
    assert_eq!((q.len(), q.count_tasks()), (5, 3));
    assert_eq!((q.take_task().unwrap().0, q.len()), (older, 3));
    assert_eq!((q.take_task().unwrap().0, q.len()), (paused, 1));
    assert_eq!(q.take_task().unwrap().0, tail);
    assert!(!q.has_pending());
    q.enqueue(s, Some(seek(0.25)), None).unwrap();
    assert_eq!(q.count_tasks(), 0);
    assert!(window.take_control().is_some());
    assert!(!q.has_pending());
}

#[test]
fn media_queue_retired_source_is_invisible_and_never_applied_or_delivered() {
    let (q, window) = ends(4);
    let (old, new) = (scope(), scope());
    q.enqueue(old, Some(pause()), Some(Task::Pause)).unwrap();
    let id = q.enqueue(new, Some(seek(1.)), Some(Task::Single("new source"))).unwrap();
    q.retire(old.film);
    assert!(q.peek_pause().is_none());
    assert_eq!(window.take_control(), Some((id, new, seek(1.))));
    assert!(window.take_control().is_none());
    assert_eq!(q.take_task(), Some((id, new, Task::Single("new source"))));
    assert!(!q.has_pending());
}

#[test]
fn media_queue_source_cancel_keeps_the_other_film() {
    let (q, window) = ends(8);
    let (a, b) = (scope(), scope());
    q.enqueue(a, None, Some(Task::Single("removed"))).unwrap();
    q.enqueue(b, Some(seek(1.)), None).unwrap();
    q.enqueue(a, Some(pause()), Some(Task::Pause)).unwrap();
    let survivor = q.enqueue(b, None, Some(Task::Single("survivor"))).unwrap();
    assert!(matches!(window.take_control().unwrap().2, Control::Seek { .. }));
    assert_eq!(q.cancel_source(a.film), 2);
    assert_eq!(q.len(), 1);
    assert!(window.take_control().is_none());
    assert_eq!(q.take_task().unwrap().0, survivor);
    assert!(!q.ended(b.film));
    assert_eq!(q.enqueue(b, None, Some(Task::Single("new"))).unwrap(), survivor + 1);
}

#[test]
fn media_queue_late_seek_completion_appends_after_pause_and_initial_batch() {
    let (q, window) = ends(5);
    let s = scope();
    let first = q.enqueue(s, Some(seek(2.2)), None).unwrap();
    let paused = q.enqueue(s, Some(pause()), Some(Task::Pause)).unwrap();
    assert_eq!(q.count_tasks(), 1, "seek completion is not reserved before decoding");
    assert_eq!([window.take_control().unwrap().0, window.take_control().unwrap().0], [first, paused]);
    let initial = q.count_tasks();
    assert_eq!(initial, 1);
    window.enqueue(s, "seeked").unwrap();
    assert_eq!((0..initial).filter_map(|_| q.take_task()).map(|row| row.0).collect::<Vec<_>>(), [paused]);
    assert_eq!(q.count_tasks(), 1);
    assert_eq!(q.take_task().unwrap().2, Task::Single("seeked"));
    assert!(!q.has_pending());
}

#[test]
fn media_queue_limit_changes_only_future_admission_and_growth_is_on_demand() {
    let (q, _window) = ends(65536);
    let s = scope();
    assert_eq!(q.0.borrow().entries.capacity(), 0);
    for _ in 0..300 { q.enqueue(s, None, Some(Task::Single("event"))).unwrap(); }
    assert_eq!(q.len(), 300);
    assert!(q.0.borrow().entries.capacity() < 65536);
    q.set_limit(0);
    assert!(q.enqueue(s, None, Some(Task::Pause)).is_err());
    assert_eq!(q.len(), 300);
    assert_eq!(ids(&q).len(), 300);
    assert!(!q.has_pending());
    q.set_limit(1);
    assert!(q.enqueue(s, None, Some(Task::Pause)).is_ok());
}

#[test]
fn media_queue_many_interleaved_controls_keep_their_order_and_leave_at_the_front() {
    const PAIRS: usize = 4096;
    let (q, window) = ends(PAIRS * 2 + 1);
    let s = scope();
    q.enqueue(s, None, Some(Task::Single("front"))).unwrap();
    for index in 0..PAIRS {
        q.enqueue(s, Some(seek(index as f64)), None).unwrap();
        q.enqueue(s, Some(Control::Pause { issued: Instant::now(), position: Duration::from_millis(index as u64) }), Some(Task::Pause)).unwrap();
    }
    assert_eq!(q.count_tasks(), PAIRS + 1);
    for index in 0..PAIRS {
        let next = window.take_control().unwrap();
        assert_eq!((next.0, next.2), ((index * 2 + 2) as u64, seek(index as f64)));
        let paused = window.take_control().unwrap();
        assert_eq!(paused.0, (index * 2 + 3) as u64);
        assert!(matches!(paused.2, Control::Pause { .. }));
    }
    assert!(window.take_control().is_none());
    assert_eq!(q.len(), PAIRS * 2 + 1);
    assert_eq!(q.take_task().unwrap().2, Task::Single("front"));
    assert!(ids(&q).into_iter().eq((0..PAIRS).map(|index| (index * 2 + 3) as u64)));
    assert_eq!(q.len(), 0);
    assert!(!q.has_pending());
}

#[test]
fn a_line_of_another_page_is_no_player() {
    use crate::wire::{Broken, Input, Wire};
    let (own, other) = (Side::new(), Side::new());
    let line = Tasks::of_page(own, 4);
    let mut bytes = crate::wire::Output::new();
    line.write(&mut bytes);
    assert_eq!(Tasks::read(&mut Input::of(other, &bytes)).err(), Some(Broken::Value));
    assert_eq!(Tasks::read(&mut Input::of(own, &bytes)).unwrap().number(), line.number());
}
