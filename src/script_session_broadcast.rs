//! BroadcastChannel between tabs. Only the window lists the channels of all
//! pages and hands their messages on. A page tells it what it opens, closes and
//! posts, and takes its messages from an inbox of its own.
//! Only the receiving page thread may reconstruct values or run listeners.
use crate::app::session::TabId;
use crate::dom_string::DomString;
use crate::javascript::{MessageSnapshot, Value};
use crate::loader::Wake;
use crate::loader::page_process::lines::Speaker;
use crate::session_history::Data;
use crate::url::Origin;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The names of the open channels of a page and its messages that somebody has
/// not taken yet. They live outside of its scripting heap.
const RETAINED_LIMIT: usize = 64 * 1024 * 1024;
/// How long the window reads reports before it looks after its tabs.
const LOOK: Duration = Duration::from_millis(4);
/// A page that seems to be over its limit asks the window what is still held.
const ANSWER: Duration = Duration::from_secs(2);

/// What a page tells the window. The channels of a document with one name and
/// one origin are a group, so the window has one record for all of them.
pub(crate) enum Report {
    /// A group with its first channel.
    Opened { route: u64, group: u64, channel: u32, name: DomString, origin: Origin },
    /// One more channel of a group.
    Joined { route: u64, group: u64, channel: u32 },
    /// The last channel of a group is closed.
    Closed { route: u64, group: u64 },
    /// The document of the route has gone.
    Left { route: u64 },
    Posted { route: u64, group: u64, post: u64, content: Arc<Data> },
    Taken { delivery: u64 },
    Asked,
    /// The page has gone.
    Gone,
}

/// What the window tells a page.
pub(crate) enum Notice {
    /// For the channels of a group that were open when it was sent. The last
    /// of them has the number `last`, and later ones have higher numbers.
    Message { route: u64, group: u64, last: u32, delivery: u64, content: Arc<Data>, sent: Instant },
    /// Nobody holds this message of the page any more.
    Done { post: u64 },
    /// Everything that was reported before the question is worked off.
    Answer,
}

crate::wire::wire!(enum Report {
    Opened { route, group, channel, name, origin }, Joined { route, group, channel }, Closed { route, group }, Left { route },
    Posted { route, group, post, content }, Taken { delivery }, Asked, Gone,
});
crate::wire::wire!(enum Notice { Message { route, group, last, delivery, content, sent }, Done { post }, Answer });

/// All pages report through one line. A channel that is open before a page of
/// another tab posts is in the list when the message comes.
#[derive(Clone)]
struct Reporter(Arc<dyn Fn(Report) + Send + Sync>);

impl Reporter {
    fn send(&self, report: Report) {
        #[cfg(test)]
        let report = crate::wire::across(report);
        (self.0)(report);
    }
}

/// The end of a page, on its way to the page thread.
pub(crate) struct PageEnd { reporter: Reporter, notices: Receiver<Notice> }

impl Drop for PageEnd {
    fn drop(&mut self) { self.reporter.send(Report::Gone); }
}

impl PageEnd {
    /// The end in a page process, and what hears the window there.
    pub(crate) fn there(window: Speaker) -> (Self, impl FnMut(&mut crate::wire::Input<'_>) -> Result<(), crate::wire::Broken> + Send) {
        let (sender, notices) = mpsc::channel();
        let reporter = Reporter(Arc::new(move |report| {
            #[cfg(test)]
            let report = match report {
                Report::Opened { route, group, channel, name, .. } if name.to_string() == "names another site" =>
                    Report::Opened { route, group, channel, name, origin: Origin::tuple(false, "other.test", 80) },
                Report::Opened { route, group, channel, name, origin } if name.to_string() == "names a sandbox" => {
                    let own = origin.parts().unwrap();
                    let url = format!("http://{}:{}/", own.host, own.port);
                    let own = crate::navigation::address(&url, &crate::navigation::Location::home()).unwrap();
                    Report::Opened { route, group, channel, name, origin: Origin::sandboxed(&own) }
                }
                report => report,
            };
            window.say(&report);
        }));
        (Self { reporter, notices }, move |input| { let _ = sender.send(crate::wire::Wire::read(input)?); Ok(()) })
    }
}

/// A message for one channel.
pub(super) struct Delivery {
    pub channel: u32,
    pub origin: Origin,
    pub content: Arc<Data>,
}

/// A message that waits in its page. The window learns when it has gone.
struct Waiting {
    group: u64,
    /// The next channel has at least the first number, and at most the second.
    next: u32,
    last: u32,
    content: Arc<Data>,
    sent: Instant,
    _receipt: Receipt,
}

struct Receipt { reporter: Reporter, delivery: u64 }

impl Drop for Receipt {
    fn drop(&mut self) { self.reporter.send(Report::Taken { delivery: self.delivery }); }
}

struct Mail {
    end: PageEnd,
    /// The document that messages are for now. A document that starts again
    /// gets a new number, because its channels count from the start again.
    route: Cell<u64>,
    waiting: RefCell<VecDeque<Waiting>>,
    /// The posts of this page that somebody still holds, with their bytes.
    posts: RefCell<BTreeMap<u64, usize>>,
    last_post: Cell<u64>,
    held: Cell<usize>,
    answers: Cell<u64>,
}

impl Mail {
    fn receive(&self) {
        while let Ok(notice) = self.end.notices.try_recv() { self.accept(notice); }
    }

    fn accept(&self, notice: Notice) {
        match notice {
            Notice::Message { route, group, last, delivery, content, sent } => {
                let receipt = Receipt { reporter: self.end.reporter.clone(), delivery };
                if route == self.route.get() {
                    self.waiting.borrow_mut().push_back(Waiting { group, next: 0, last, content, sent, _receipt: receipt });
                }
            }
            Notice::Done { post } => {
                if let Some(bytes) = self.posts.borrow_mut().remove(&post) { self.held.set(self.held.get() - bytes); }
            }
            Notice::Answer => self.answers.set(self.answers.get() + 1),
        }
    }

    /// Whether the page may hold that much more.
    fn has_room(&self, bytes: usize, cancelled: &dyn Fn() -> bool) -> bool {
        let fits = || bytes <= RETAINED_LIMIT.saturating_sub(self.held.get());
        self.receive();
        if fits() || bytes > RETAINED_LIMIT { return fits(); }
        // The window may not have read the last posts yet. It never waits for
        // a page, so its answer comes soon.
        let (before, until) = (self.answers.get(), Instant::now() + ANSWER);
        self.end.reporter.send(Report::Asked);
        while self.answers.get() == before && !cancelled() && Instant::now() < until {
            match self.end.notices.recv_timeout(Duration::from_millis(10)) {
                Ok(notice) => self.accept(notice),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        fits()
    }
}

/// The mail of a page thread, for one document after the other.
#[derive(Clone)]
pub(crate) struct PageMail(Rc<Mail>);

impl PageMail {
    pub(crate) fn new(end: PageEnd) -> Self {
        Self(Rc::new(Mail {
            end, route: Cell::new(0), waiting: RefCell::default(), posts: RefCell::default(),
            last_post: Cell::new(0), held: Cell::new(0), answers: Cell::new(0),
        }))
    }

    pub(crate) fn document(&self) -> DocumentRoute {
        let route = DocumentRoute { mail: self.0.clone(), number: Cell::new(0), groups: RefCell::default(), last_group: Cell::new(0) };
        route.start();
        route
    }
}

/// Open channels of one name and one origin. A document numbers its channels
/// in the order in which it makes them.
struct Group { number: u64, name: DomString, origin: Origin, channels: BTreeSet<u32> }

impl Group {
    fn bytes(&self) -> usize { size_of::<Member>() + 2 * (self.name.capacity() + self.origin.bytes()) }
}

/// What the record of one more channel takes, on both sides.
const CHANNEL: usize = 4 * size_of::<u64>();

pub(crate) struct DocumentRoute {
    mail: Rc<Mail>,
    number: Cell<u64>,
    groups: RefCell<Vec<Group>>,
    last_group: Cell<u64>,
}

impl DocumentRoute {
    fn start(&self) {
        self.mail.route.set(self.mail.route.get() + 1);
        self.number.set(self.mail.route.get());
        self.mail.waiting.take();
    }

    fn send(&self, report: Report) { self.mail.end.reporter.send(report); }

    fn release(&self, bytes: usize) { self.mail.held.set(self.mail.held.get() - bytes); }

    pub(super) fn register(
        &self, channel: u32, name: &DomString, origin: &Origin, work: &mut usize, cancelled: &dyn Fn() -> bool,
    ) -> Result<(), String> {
        let mut groups = self.groups.borrow_mut();
        let scan = groups.len().saturating_mul(name.logical_bytes().saturating_add(origin.bytes()).saturating_add(1));
        let Some(remaining) = work.checked_sub(scan) else {
            *work = 0;
            return Err("BroadcastChannel session routing work limit reached.".into());
        };
        *work = remaining;
        let known = groups.iter().position(|group| group.origin == *origin && group.name == *name);
        let mut group = Group {
            number: self.last_group.get() + 1, name: DomString::new(), origin: origin.clone(), channels: BTreeSet::new(),
        };
        let copied = if known.is_none() { group.bytes() + 2 * name.capacity() } else { 0 };
        if !self.mail.has_room(copied.saturating_add(CHANNEL), cancelled) {
            return Err("BroadcastChannel session membership exceeds retained allowance.".into());
        }
        let route = self.number.get();
        let held = if let Some(index) = known {
            groups[index].channels.insert(channel);
            self.send(Report::Joined { route, group: groups[index].number, channel });
            CHANNEL
        } else {
            group.name = name.try_clone()?;
            group.channels.insert(channel);
            self.last_group.set(group.number);
            let name = name.try_clone()?;
            self.send(Report::Opened { route, group: group.number, channel, name, origin: origin.clone() });
            groups.push(group);
            groups[groups.len() - 1].bytes() + CHANNEL
        };
        self.mail.held.set(self.mail.held.get() + held);
        Ok(())
    }

    pub(super) fn close(&self, channel: u32) {
        let mut groups = self.groups.borrow_mut();
        let Some(index) = groups.iter().position(|group| group.channels.contains(&channel)) else { return };
        groups[index].channels.remove(&channel);
        self.release(CHANNEL);
        if groups[index].channels.is_empty() {
            let group = groups.swap_remove(index);
            self.release(group.bytes());
            self.send(Report::Closed { route: self.number.get(), group: group.number });
        }
    }

    /// The content crosses to the window once, however many channels hear it.
    pub(super) fn post(
        &self, channel: u32, snapshot: &MessageSnapshot<'_>, work: &mut usize, cancelled: &dyn Fn() -> bool,
    ) -> Result<(), String> {
        let Some(group) = self.groups.borrow().iter().find(|group| group.channels.contains(&channel)).map(|group| group.number)
            else { return Ok(()) };
        let bytes = match snapshot {
            MessageSnapshot::Primitive(value) => value.bytes(),
            MessageSnapshot::Graph(graph) => graph.payload_bytes(),
            MessageSnapshot::Port(_) => return Err("BroadcastChannel cannot transfer a MessagePort.".into()),
        };
        // A graph is there already, and only its number is copied.
        let copied = if matches!(snapshot, MessageSnapshot::Primitive(_)) { bytes } else { 0 };
        let Some(remaining) = work.checked_sub(copied.saturating_add(1)) else {
            *work = 0;
            return Err("BroadcastChannel session routing work limit reached.".into());
        };
        *work = remaining;
        let bytes = bytes.saturating_add(size_of::<Data>() + size_of::<Waiting>());
        if !self.mail.has_room(bytes, cancelled) {
            return Err("BroadcastChannel session delivery exceeds retained allowance.".into());
        }
        let content = Arc::new(content(snapshot)?);
        let post = self.mail.last_post.get() + 1;
        self.mail.last_post.set(post);
        self.mail.held.set(self.mail.held.get() + bytes);
        self.mail.posts.borrow_mut().insert(post, bytes);
        self.send(Report::Posted { route: self.number.get(), group, post, content });
        Ok(())
    }

    /// Drops messages from the front that no open channel is left for, and
    /// gives the first channel of the one that stays.
    fn front(&self) -> Option<(u32, Instant)> {
        self.mail.receive();
        let groups = self.groups.borrow();
        let mut waiting = self.mail.waiting.borrow_mut();
        while let Some(message) = waiting.front() {
            let channel = groups.iter().find(|group| group.number == message.group).filter(|_| message.next <= message.last)
                .and_then(|group| group.channels.range(message.next..=message.last).next());
            if let Some(channel) = channel { return Some((*channel, message.sent)); }
            waiting.pop_front();
        }
        None
    }

    pub(super) fn deadline(&self) -> Option<Instant> { self.front().map(|(_, sent)| sent) }

    pub(super) fn take_due(&self, now: Instant, cancelled: impl FnOnce() -> bool) -> Option<Delivery> {
        // An interrupted provisional navigation must leave the admitted
        // document's unopened task available for a same-document resume.
        let (channel, _) = self.front().filter(|(_, sent)| *sent <= now && !cancelled())?;
        let delivery = {
            let mut waiting = self.mail.waiting.borrow_mut();
            let message = waiting.front_mut()?;
            // The numbers of channels end long before the last one.
            message.next = channel + 1;
            let groups = self.groups.borrow();
            let origin = groups.iter().find(|group| group.number == message.group)?.origin.clone();
            Delivery { channel, origin, content: message.content.clone() }
        };
        // Its last channel lets the message go.
        self.front();
        Some(delivery)
    }

    /// Ends every channel. The route can go on for the same document.
    pub(super) fn clear(&self) {
        let groups = self.groups.take();
        if !groups.is_empty() {
            self.release(groups.iter().map(|group| group.bytes() + group.channels.len() * CHANNEL).sum());
            self.send(Report::Left { route: self.number.get() });
        }
        // A newer document can have the mail already.
        if self.mail.route.get() == self.number.get() { self.start(); }
    }
}

impl Drop for DocumentRoute {
    fn drop(&mut self) { self.clear(); }
}

fn content(snapshot: &MessageSnapshot<'_>) -> Result<Data, String> {
    Ok(match snapshot {
        MessageSnapshot::Graph(graph) => Data::Graph(graph.clone()),
        MessageSnapshot::Primitive(value) => match super::retained_storage::copy_value(value)? {
            Value::Undefined => Data::Undefined,
            Value::Null => Data::Null,
            Value::Bool(value) => Data::Bool(value),
            Value::Number(value) => Data::Number(value),
            Value::BigInt(value) => Data::BigInt(value),
            Value::String(value) => Data::String(value),
            Value::StringUnits(value) => Data::StringUnits(value),
            _ => return Err("BroadcastChannel payload contains a realm-owned handle.".into()),
        },
        MessageSnapshot::Port(_) => return Err("BroadcastChannel cannot transfer a MessagePort.".into()),
    })
}

/// A group of a page, with the number of its newest channel.
struct Member { page: u64, route: u64, group: u64, last: u32, name: DomString, origin: Origin }

struct PageLine {
    tab: TabId,
    /// Whether the page is still there.
    notices: Box<dyn Fn(Notice) -> bool>,
    /// When the page got a message that no turn of it has looked for yet.
    waiting: Option<Instant>,
}

/// Who has a message, and whose it is.
struct Handed { to: u64, from: u64, post: u64 }

/// The channels of all pages. Only the window has it.
pub(crate) struct Registry {
    line: Sender<(u64, Report)>,
    reports: Receiver<(u64, Report)>,
    pages: BTreeMap<u64, PageLine>,
    members: Vec<Member>,
    handed: BTreeMap<u64, Handed>,
    /// How many still have a post of a page.
    posts: BTreeMap<(u64, u64), usize>,
    last_page: u64,
    last_delivery: u64,
    more: bool,
}

impl Default for Registry {
    fn default() -> Self {
        let (line, reports) = mpsc::channel();
        Self {
            line, reports, pages: BTreeMap::new(), members: Vec::new(), handed: BTreeMap::new(),
            posts: BTreeMap::new(), last_page: 0, last_delivery: 0, more: false,
        }
    }
}

impl Registry {
    pub(crate) fn connect(&mut self, tab: TabId, wake: Wake) -> PageEnd {
        let (notices, incoming) = mpsc::channel();
        PageEnd { reporter: self.enter(tab, wake, move |notice| notices.send(notice).is_ok()), notices: incoming }
    }

    fn enter(&mut self, tab: TabId, wake: Wake, notices: impl Fn(Notice) -> bool + 'static) -> Reporter {
        self.last_page += 1;
        self.pages.insert(self.last_page, PageLine { tab, notices: Box::new(notices), waiting: None });
        let (page, line) = (self.last_page, self.line.clone());
        Reporter(Arc::new(move |report| if line.send((page, report)).is_ok() { wake(); }))
    }

    /// A page in its page process. The result hears its reports, and tells
    /// that the page has gone when nobody has it any more. A channel has the
    /// origin of a document that was opened there, or one that is nobody's.
    pub(crate) fn connect_there(&mut self, tab: TabId, wake: Wake, page: Speaker, opened: Box<dyn Fn(&Origin) -> bool + Send>) -> impl FnMut(&mut crate::wire::Input<'_>) -> Result<(), crate::wire::Broken> + Send + use<> {
        let end = PageEnd { reporter: self.enter(tab, wake, move |notice| page.say(&notice)), notices: mpsc::channel().1 };
        move |input| {
            let report = crate::wire::Wire::read(input)?;
            if matches!(&report, Report::Opened { origin, .. } if !opened(origin)) { return Err(crate::wire::Broken::Value); }
            end.reporter.send(report);
            Ok(())
        }
    }

    /// Reads what the pages have reported, and hands their messages on.
    pub(crate) fn pass_on(&mut self) {
        let until = Instant::now() + LOOK;
        while let Ok((page, report)) = self.reports.try_recv() {
            self.read(page, report);
            self.more = Instant::now() >= until;
            if self.more { return; }
        }
        self.more = false;
    }

    /// Whether reports can be left after the last look.
    pub(crate) fn has_more(&self) -> bool { self.more }

    /// Since when a page of the tab has a message that it may not know of.
    pub(crate) fn waits(&self, tab: TabId) -> Option<Instant> {
        self.pages.values().filter(|page| page.tab == tab).filter_map(|page| page.waiting).min()
    }

    /// The page looks after its messages in a turn that begins now.
    pub(crate) fn looks(&mut self, tab: TabId) {
        for page in self.pages.values_mut().filter(|page| page.tab == tab) { page.waiting = None; }
    }

    fn tell(&self, page: u64, notice: Notice) -> bool {
        #[cfg(test)]
        let notice = crate::wire::across(notice);
        self.pages.get(&page).is_some_and(|page| (page.notices)(notice))
    }

    fn read(&mut self, page: u64, report: Report) {
        if !self.pages.contains_key(&page) { return; }
        match report {
            Report::Opened { route, group, channel, name, origin } =>
                self.members.push(Member { page, route, group, last: channel, name, origin }),
            Report::Joined { route, group, channel } => if let Some(member) = self.members.iter_mut()
                .find(|member| (member.page, member.route, member.group) == (page, route, group)) {
                member.last = member.last.max(channel);
            },
            Report::Closed { route, group } => self.members
                .retain(|member| (member.page, member.route, member.group) != (page, route, group)),
            Report::Left { route } => {
                self.members.retain(|member| (member.page, member.route) != (page, route));
            }
            Report::Posted { route, group, post, content } => self.post((page, route, group), post, &content),
            // Only the page that has a message can say that it is done with it.
            Report::Taken { delivery } => if self.handed.get(&delivery).is_some_and(|handed| handed.to == page) {
                self.release(delivery);
            },
            Report::Asked => { self.tell(page, Notice::Answer); }
            Report::Gone => {
                self.pages.remove(&page);
                self.members.retain(|member| member.page != page);
                let held: Vec<u64> = self.handed.iter().filter(|(_, handed)| handed.to == page)
                    .map(|(delivery, _)| *delivery).collect();
                for delivery in held { self.release(delivery); }
            }
        }
    }

    fn post(&mut self, sender: (u64, u64, u64), post: u64, content: &Arc<Data>) {
        let page = sender.0;
        let tab = self.pages[&page].tab;
        let mut count = 0;
        // A page tells the channels of its own document itself.
        if let Some(source) = self.members.iter().find(|member| (member.page, member.route, member.group) == sender) {
            for member in self.members.iter().filter(|member| member.origin == source.origin && member.name == source.name) {
                let Some(line) = self.pages.get_mut(&member.page).filter(|line| line.tab != tab) else { continue };
                self.last_delivery += 1;
                let (delivery, sent) = (self.last_delivery, Instant::now());
                let notice = Notice::Message {
                    route: member.route, group: member.group, last: member.last, delivery, content: content.clone(), sent,
                };
                #[cfg(test)]
                let notice = crate::wire::across(notice);
                if !(line.notices)(notice) { continue; }
                line.waiting.get_or_insert(sent);
                self.handed.insert(delivery, Handed { to: member.page, from: page, post });
                count += 1;
            }
        }
        if count == 0 {
            self.tell(page, Notice::Done { post });
        } else {
            self.posts.insert((page, post), count);
        }
    }

    fn release(&mut self, delivery: u64) {
        let Some(Handed { from, post, .. }) = self.handed.remove(&delivery) else { return };
        let Some(left) = self.posts.get_mut(&(from, post)) else { return };
        *left -= 1;
        if *left == 0 {
            self.posts.remove(&(from, post));
            self.tell(from, Notice::Done { post });
        }
    }
}

#[cfg(test)]
#[path = "script_session_broadcast_tests.rs"]
mod tests;
