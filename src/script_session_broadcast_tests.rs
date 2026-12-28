use super::*;
use crate::app::App;
use crate::app::session::{Limits, Session};
use std::sync::atomic::{AtomicUsize, Ordering};

const NAME: &str = "test";

struct Tabs { session: Session, registry: Registry, wakes: Arc<AtomicUsize> }

impl Tabs {
    fn new() -> Self {
        let session = Session::adopt(Box::new(App::new()), Limits::default()).ok().unwrap();
        Self { session, registry: Registry::default(), wakes: Arc::default() }
    }

    fn tab(&mut self) -> TabId {
        let window = self.session.window_ids().next().unwrap();
        self.session.new_tab(window).unwrap()
    }

    fn page(&mut self, tab: TabId) -> PageMail {
        let wakes = self.wakes.clone();
        PageMail::new(self.registry.connect(tab, Arc::new(move || { wakes.fetch_add(1, Ordering::Relaxed); })))
    }

    /// A page of a new tab with one open channel.
    fn listener(&mut self) -> (TabId, PageMail, DocumentRoute) {
        let tab = self.tab();
        let mail = self.page(tab);
        let route = mail.document();
        open(&route, 1, NAME);
        (tab, mail, route)
    }

    /// Nothing of a page or a message is left.
    fn is_empty(&self) -> bool {
        self.registry.members.is_empty() && self.registry.handed.is_empty() && self.registry.posts.is_empty()
    }
}

fn origin() -> Origin { Origin::tuple(false, "example.invalid", 80) }
fn open(route: &DocumentRoute, channel: u32, name: &str) {
    route.register(channel, &DomString::from(name), &origin(), &mut usize::MAX.clone(), &|| false).unwrap();
}
fn post(route: &DocumentRoute, channel: u32, text: &str) -> Result<(), String> {
    let value = Value::String(text.to_owned());
    route.post(channel, &MessageSnapshot::Primitive(&value), &mut usize::MAX.clone(), &|| false)
}
fn next(route: &DocumentRoute) -> Option<(u32, String)> {
    let delivery = route.take_due(Instant::now(), || false)?;
    assert_eq!(delivery.origin, origin());
    let Data::String(text) = delivery.content.as_ref() else { panic!("another content") };
    Some((delivery.channel, text.clone()))
}
/// What the open channels of a document take of its limit.
fn records(route: &DocumentRoute) -> usize {
    route.groups.borrow().iter().map(|group| group.bytes() + group.channels.len() * CHANNEL).sum()
}
fn heard(channel: u32, text: &str) -> Option<(u32, String)> { Some((channel, text.to_owned())) }

#[test]
fn every_report_and_notice_crosses_as_bytes() {
    let mut pick = crate::wire::Pick::default();
    let mut round = 0;
    while round < 40 || !pick.unseen().is_empty() {
        crate::wire::check(&Report::any(&mut pick), Report::write, Report::read);
        crate::wire::check(&Notice::any(&mut pick), Notice::write, Notice::read);
        round += 1;
    }
}
use crate::wire::Wire;

#[test]
fn a_message_goes_through_the_window_to_the_same_channel_in_other_tabs() {
    let mut tabs = Tabs::new();
    let (_, sender_mail, sender) = tabs.listener();
    let (first, _first_mail, one) = tabs.listener();
    let (second, _second_mail, two) = tabs.listener();
    open(&one, 2, NAME);
    open(&one, 3, "other");
    two.register(2, &DomString::from(NAME), &Origin::tuple(true, "example.invalid", 443), &mut usize::MAX.clone(), &|| false).unwrap();
    post(&sender, 1, "a").unwrap();
    // Nobody but the window hands it on.
    assert_eq!((next(&one), one.deadline()), (None, None));
    tabs.registry.pass_on();
    assert!(!tabs.registry.has_more());
    assert!(tabs.registry.waits(first).is_some() && tabs.registry.waits(second).is_some());
    assert!(one.deadline().is_some_and(|due| due <= Instant::now()));
    assert_eq!((next(&one), next(&one), next(&one)), (heard(1, "a"), heard(2, "a"), None));
    assert_eq!((next(&two), next(&two)), (heard(1, "a"), None));
    // The sender hears nothing. Its page tells its own channels itself.
    assert_eq!(next(&sender), None);
    tabs.registry.looks(first);
    assert!(tabs.registry.waits(first).is_none() && tabs.registry.waits(second).is_some());
    // Those who took it say so, and the message counts no longer.
    let names = records(&sender);
    assert!(sender_mail.0.held.get() > names);
    tabs.registry.pass_on();
    sender_mail.0.receive();
    assert_eq!(sender_mail.0.held.get(), names);
    assert!(tabs.registry.handed.is_empty() && tabs.registry.posts.is_empty());
}

#[test]
fn a_channel_that_was_open_first_hears_the_message() {
    let mut tabs = Tabs::new();
    let (_, _mail, sender) = tabs.listener();
    // The window has seen neither of them when both reports are there.
    let (_, _mail, late) = tabs.listener();
    post(&sender, 1, "a").unwrap();
    open(&late, 2, NAME);
    tabs.registry.pass_on();
    assert_eq!((next(&late), next(&late)), (heard(1, "a"), None));
}

#[test]
fn a_closed_channel_and_an_older_document_hear_nothing() {
    let mut tabs = Tabs::new();
    let (_, _mail, sender) = tabs.listener();
    let (_, mail, route) = tabs.listener();
    open(&route, 2, NAME);
    post(&sender, 1, "a").unwrap();
    tabs.registry.pass_on();
    assert!(route.deadline().is_some());
    route.close(1);
    assert_eq!((next(&route), next(&route)), (heard(2, "a"), None));
    // A closed channel says nothing either.
    post(&route, 1, "b").unwrap();
    tabs.registry.pass_on();
    assert_eq!(next(&sender), None);
    // The document starts again. Its first channel has the number of the old one.
    post(&sender, 1, "c").unwrap();
    tabs.registry.pass_on();
    route.clear();
    open(&route, 2, NAME);
    assert_eq!(next(&route), None);
    post(&sender, 1, "d").unwrap();
    tabs.registry.pass_on();
    assert_eq!((next(&route), next(&route)), (heard(2, "d"), None));
    // The next document has the mail before the last one has gone.
    let newer = mail.document();
    open(&newer, 2, NAME);
    drop(route);
    post(&sender, 1, "e").unwrap();
    tabs.registry.pass_on();
    assert_eq!((next(&newer), next(&newer)), (heard(2, "e"), None));
}

#[test]
fn an_interrupted_turn_leaves_its_message() {
    let mut tabs = Tabs::new();
    let (_, _mail, sender) = tabs.listener();
    let (_, _mail, route) = tabs.listener();
    post(&sender, 1, "a").unwrap();
    tabs.registry.pass_on();
    assert!(route.take_due(Instant::now(), || true).is_none());
    assert!(route.take_due(route.deadline().unwrap() - Duration::from_millis(1), || false).is_none());
    assert_eq!(next(&route), heard(1, "a"));
}

#[test]
fn a_message_over_the_limit_is_refused_at_once() {
    let mut tabs = Tabs::new();
    let (_, mail, sender) = tabs.listener();
    let (_, other_mail, route) = tabs.listener();
    tabs.registry.pass_on();
    // Too much for an empty page needs no answer of the window.
    let wakes = tabs.wakes.load(Ordering::Relaxed);
    assert!(sender.post(1, &MessageSnapshot::Primitive(&Value::String("x".repeat(RETAINED_LIMIT))), &mut usize::MAX.clone(),
        &|| panic!("nothing to wait for")).is_err());
    assert_eq!(tabs.wakes.load(Ordering::Relaxed), wakes);
    let half = "x".repeat(RETAINED_LIMIT / 2);
    post(&sender, 1, &half).unwrap();
    let refused = |tabs: &mut Tabs| {
        let value = Value::String(half.clone());
        let registry = RefCell::new(&mut tabs.registry);
        sender.post(1, &MessageSnapshot::Primitive(&value), &mut usize::MAX.clone(), &|| {
            // The window works while the page waits for its answer.
            registry.borrow_mut().pass_on();
            false
        }).is_err()
    };
    assert!(refused(&mut tabs), "another page still has the first half");
    // Other pages have a limit of their own.
    post(&route, 1, "small").unwrap();
    assert_eq!(next(&route).map(|(channel, _)| channel), Some(1));
    assert!(!refused(&mut tabs), "the first half has gone");
    // Without listeners nothing is held, however much is sent.
    drop((route, other_mail));
    for _ in 0..4 { assert!(!refused(&mut tabs)); }
    tabs.registry.pass_on();
    mail.0.receive();
    assert_eq!(mail.0.held.get(), records(&sender));
    // A page that was stopped does not wait.
    mail.0.held.set(RETAINED_LIMIT);
    let value = Value::Null;
    assert!(sender.post(1, &MessageSnapshot::Primitive(&value), &mut usize::MAX.clone(), &|| true).is_err());
    assert!(sender.post(1, &MessageSnapshot::Primitive(&value), &mut 0, &|| false).is_err());
}

#[test]
fn a_page_that_has_gone_leaves_nothing_behind() {
    let mut tabs = Tabs::new();
    let (_, mail, sender) = tabs.listener();
    let (_, gone_mail, gone) = tabs.listener();
    let (_, kept_mail, kept) = tabs.listener();
    post(&sender, 1, "a").unwrap();
    tabs.registry.pass_on();
    assert!(gone.deadline().is_some());
    drop((gone, gone_mail));
    tabs.registry.pass_on();
    assert_eq!(tabs.registry.handed.len(), 1);
    // The sender goes too, and its message still arrives.
    post(&sender, 1, "b").unwrap();
    drop((sender, mail));
    tabs.registry.pass_on();
    assert_eq!((next(&kept), next(&kept)), (heard(1, "a"), heard(1, "b")));
    drop((kept, kept_mail));
    tabs.registry.pass_on();
    assert!(tabs.is_empty() && tabs.registry.pages.is_empty());
}

#[test]
fn only_the_receiver_can_say_that_a_message_was_taken() {
    let mut tabs = Tabs::new();
    let (_, mail, sender) = tabs.listener();
    let (_, _mail, route) = tabs.listener();
    post(&sender, 1, "a").unwrap();
    tabs.registry.pass_on();
    let delivery = *tabs.registry.handed.keys().next().unwrap();
    mail.0.end.reporter.send(Report::Taken { delivery });
    tabs.registry.pass_on();
    assert_eq!(tabs.registry.handed.len(), 1);
    assert_eq!(next(&route), heard(1, "a"));
    tabs.registry.pass_on();
    assert!(tabs.registry.handed.is_empty());
}

#[test]
fn a_page_with_many_channels_gets_a_message_once() {
    let mut tabs = Tabs::new();
    let (_, mail, sender) = tabs.listener();
    let (_, _mail, route) = tabs.listener();
    for channel in 2..=500 { open(&route, channel, NAME); }
    post(&sender, 1, "a").unwrap();
    // So many reports can take more than one look.
    tabs.registry.pass_on();
    while tabs.registry.has_more() { tabs.registry.pass_on(); }
    assert_eq!((tabs.registry.members.len(), tabs.registry.handed.len()), (2, 1));
    // One that opens after the message was sent does not hear it.
    open(&route, 501, NAME);
    route.close(3);
    for channel in (1..=500).filter(|channel| *channel != 3) {
        // The sender holds it until the last one has it.
        tabs.registry.pass_on();
        assert_eq!(tabs.registry.handed.len(), 1);
        assert_eq!(next(&route), heard(channel, "a"));
    }
    assert_eq!(next(&route), None);
    tabs.registry.pass_on();
    mail.0.receive();
    assert_eq!(mail.0.held.get(), records(&sender));
}

#[test]
fn many_reports_leave_the_window_time_for_its_tabs() {
    let mut tabs = Tabs::new();
    let (_, _mail, sender) = tabs.listener();
    for _ in 0..100_000 { post(&sender, 1, "").unwrap(); }
    tabs.registry.pass_on();
    assert!(tabs.registry.has_more());
    let mut looks = 1;
    while tabs.registry.has_more() { tabs.registry.pass_on(); looks += 1; }
    assert!(looks > 1 && tabs.registry.reports.try_recv().is_err());
}
